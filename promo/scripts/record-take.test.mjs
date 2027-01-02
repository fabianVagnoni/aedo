import { expect, test } from "bun:test";
import { listenInPage, said, shapeA, shapeB, timesIn } from "./record-take.mjs";

const note = (id, state, text = null) => ({
  id,
  state,
  text,
  length_secs: 124,
});
const changed = (at, ...notes) => ({
  event: "voice-notes-changed",
  at,
  payload: { notes },
});

test("each press becomes a take, counted from its first change", () => {
  const takes = shapeA([
    changed(1000, note(1, { state: "saving" })),
    changed(1900, note(1, { state: "transcribing", percent: 0 })),
    changed(3000, note(1, { state: "transcribing", percent: 40 })),
    changed(5200, note(1, { state: "done" }, "Hola.")),
    changed(
      9000,
      note(2, { state: "saving" }),
      note(1, { state: "done" }, "Hola."),
    ),
    changed(9500, note(2, { state: "transcribing", percent: 10 })),
    changed(12000, note(2, { state: "done" }, "Adiós.")),
  ]);
  expect(takes).toEqual([
    {
      staged: false,
      source: null,
      text: "Hola.",
      answer: "",
      lengthSecs: 124,
      cardMs: null,
      waitMs: 4200,
      progress: [
        { atMs: 900, percent: 0 },
        { atMs: 2000, percent: 40 },
      ],
    },
    {
      staged: false,
      source: null,
      text: "Adiós.",
      answer: "",
      lengthSecs: 124,
      cardMs: null,
      waitMs: 3000,
      progress: [{ atMs: 500, percent: 10 }],
    },
  ]);
});

test("a press that never got its text is left out", () => {
  expect(shapeA([changed(0, note(1, { state: "saving" }))])).toEqual([]);
});

test("a dictation becomes live words, smoothed bars and the real waits", () => {
  const [take] = shapeB([
    { event: "show-overlay", at: 100, payload: "streaming" },
    { event: "mic-level", at: 200, payload: Array(16).fill(1) },
    { event: "mic-level", at: 250, payload: Array(16).fill(1) },
    {
      event: "stream-text-event",
      at: 700,
      payload: { committed: "Hi", tentative: "Sam" },
    },
    {
      event: "stream-phase-event",
      at: 4100,
      payload: { phase: "working", kind: "transcribing" },
    },
    {
      event: "stream-phase-event",
      at: 4300,
      payload: { phase: "working", kind: "polishing" },
    },
    { event: "hide-overlay", at: 4500, payload: null },
  ]);
  expect(take.kind).toBe("dictation");
  expect(take.live).toEqual([{ atMs: 600, committed: "Hi", tentative: "Sam" }]);
  expect(
    take.bars.map((b) => [b.atMs, b.bars.length, +b.bars[0].toFixed(2)]),
  ).toEqual([
    [100, 9, 0.3],
    [150, 9, 0.51],
  ]);
  expect(take.releaseMs).toBe(4000);
  expect(take.workingMs).toBe(400);
});

test("a reading keeps how long the pill was up", () => {
  expect(
    shapeB([
      { event: "show-overlay", at: 100, payload: "reading" },
      { event: "hide-overlay", at: 5100, payload: null },
    ]),
  ).toEqual([{ kind: "reading", delayMs: null, shownMs: 5000 }]);
});

test("a message that was already on the card is not a take", () => {
  const old = note(1, { state: "done" }, "Ayer.");
  expect(
    shapeA([
      changed(0, note(2, { state: "saving" }), old),
      changed(4000, note(2, { state: "done" }, "Hoy."), old),
    ]).map((t) => t.text),
  ).toEqual(["Hoy."]);
});

const LOG = [
  "[2026-12-28][09:34:09][handy_app_lib::voice_notes][INFO] voice notes: pick saved, 127 ms",
  "[2026-12-28][09:34:09][handy_app_lib::voice_notes][INFO] voice notes: claim opened",
  "[2026-12-28][09:35:00][handy_app_lib::tts::read_aloud][INFO] [read-aloud] first audio 412 ms after the shortcut's release",
  "[2026-12-28][09:37:03][handy_app_lib::voice_notes][INFO] voice notes: pick saved, 450 ms",
].join("\r\n");

test("the app's log says how long after the keys things began", () => {
  expect(timesIn(LOG)).toEqual({ cards: [127, 450], voices: [412] });
});

test("the wait counts from the keys, not from the card", () => {
  const events = [
    changed(450, note(1, { state: "saving" })),
    changed(1350, note(1, { state: "transcribing", percent: 0 })),
    changed(5000, note(1, { state: "done" }, "Hola.")),
  ];
  const [take] = shapeA(events, { cards: [450], voices: [] });
  expect(take.cardMs).toBe(450);
  expect(take.waitMs).toBe(5000);
  expect(take.progress).toEqual([{ atMs: 1350, percent: 0 }]);
});

test("a card the log can't place says so instead of guessing", () => {
  const events = [
    changed(0, note(1, { state: "saving" })),
    changed(4000, note(1, { state: "done" }, "Hola.")),
  ];
  expect(
    shapeA(events, { cards: [120, 130], voices: [] })[0].cardMs,
  ).toBeNull();
});

test("a message saved by hand while recording has no keys to count from", () => {
  const events = [
    changed(0, note(1, { state: "waiting" })),
    changed(900, note(1, { state: "done" }, "Sin teclas.")),
    changed(2000, note(2, { state: "saving" })),
    changed(6000, note(2, { state: "done" }, "Con teclas.")),
  ];
  const takes = shapeA(events, { cards: [130], voices: [] });
  expect(takes.map((t) => t.cardMs)).toEqual([null, 130]);
});

test("each reading has its own wait for the voice", () => {
  const reading = (at) => [
    { event: "show-overlay", at, payload: "reading" },
    { event: "hide-overlay", at: at + 5000, payload: null },
  ];
  const events = [...reading(0), ...reading(9000)];
  expect(
    shapeB(events, { cards: [], voices: [900, 410] }).map((r) => r.delayMs),
  ).toEqual([900, 410]);
});

test("starting the recorder again doesn't hear everything twice", () => {
  const listens = [];
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: (_, { event }) => listens.push(event),
      transformCallback: (f) => f,
    },
  };
  listenInPage(["mic-level", "hide-overlay"]);
  listenInPage(["mic-level", "hide-overlay"]);
  delete globalThis.window;
  expect(listens).toEqual(["mic-level", "hide-overlay"]);
});

test("what it prints never has the words in it", () => {
  const lines = [
    said(changed(0, note(1, { state: "done" }, "Un secreto."))),
    said({
      event: "stream-text-event",
      payload: { committed: "Un secreto", tentative: "más" },
    }),
  ];
  expect(lines.join(" ")).not.toContain("secreto");
  expect(lines[0]).toContain("done");
});

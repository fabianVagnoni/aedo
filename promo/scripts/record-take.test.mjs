import { expect, test } from "bun:test";
import { shapeA, shapeB } from "./record-take.mjs";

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
      final: false,
      source: null,
      text: "Hola.",
      lengthSecs: 124,
      waitMs: 4200,
      progress: [
        { atMs: 900, percent: 0 },
        { atMs: 2000, percent: 40 },
      ],
    },
    {
      final: false,
      source: null,
      text: "Adiós.",
      lengthSecs: 124,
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
  ).toEqual([{ kind: "reading", shownMs: 5000 }]);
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

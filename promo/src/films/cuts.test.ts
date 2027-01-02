import { expect, test } from "bun:test";
import { between } from "../kit/motion";
import { readMs, shot, startOf } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { beatsA } from "./a/beats";
import { cuesA } from "./a/sound";
import { LINES_A, linesA, timelineA } from "./a/timeline";
import { beatsB } from "./b/beats";
import { cuesB } from "./b/sound";
import { LINES_B_TALL, timelineB } from "./b/timeline";

/** The lengths below belong to these waits, whatever the takes say later. */
const draftA = { ...A, cardMs: 120, waitMs: 5000, answer: "A las nueve." };

const ids = (t: ReturnType<typeof timelineA>) => t.shots.map((s) => s.id);
const long = (t: ReturnType<typeof timelineA>, id: string) => {
  const { fromMs, toMs } = shot(t, id);
  return toMs - fromMs;
};

test("the tall cut of A: message, keys, card, last line, the real chat, big line, no cloud, address", () => {
  const t = timelineA(draftA, "tall");
  expect(ids(t)).toEqual([
    "arrive",
    "press",
    "wait",
    "land",
    "end",
    "real",
    "line",
    "safe",
    "card",
  ]);
  expect(Math.abs(t.totalMs - 27800)).toBeLessThanOrEqual(500);
});

test("A's loop goes from the keys to the last line, in about 10 s", () => {
  const t = timelineA(draftA, "loop");
  expect(ids(t)).toEqual(["arrive", "press", "wait", "land", "end"]);
  expect(Math.abs(t.totalMs - 10000)).toBeLessThanOrEqual(500);
});

test("the tall cut of B is the whole exchange, without the big lines", () => {
  expect(ids(timelineB(B, "tall"))).toEqual([
    "select",
    "read",
    "answer",
    "working",
    "written",
    "local",
    "card",
  ]);
});

test("B's loop: the ground turns, the reply is spoken, the text is clean", () => {
  const t = timelineB(B, "loop");
  expect(ids(t)).toEqual(["lineRead", "answer", "working", "written"]);
  expect(startOf(t, "answer")).toBeGreaterThan(0);
});

test("no cut shortens what really took time", () => {
  for (const cut of ["film", "tall", "loop"] as const) {
    const a = beatsA(A, cut);
    expect(a.landMs - a.keys[2]).toBe(A.waitMs);
    expect(long(timelineB(B, cut), "answer")).toBe(B.releaseMs);
    expect(long(timelineB(B, cut), "working")).toBe(B.workingMs);
  }
  const tall = beatsB(B, "tall");
  expect(tall.readVoice - tall.readTap).toBe(B.readDelayMs);
});

test("every line of the tall cuts can be read", () => {
  for (const [t, lines] of [
    [timelineA(A, "tall"), linesA(A, "tall")],
    [timelineB(B, "tall"), LINES_B_TALL],
  ] as const) {
    for (const [id, line] of Object.entries(lines)) {
      expect(long(t, id)).toBeGreaterThanOrEqual(readMs(line));
    }
  }
});

test("the answer can be read once the scroll stops, however long it is", () => {
  const long = {
    ...A,
    answer:
      "Total, que al final la cena es a las nueve y cuarto en el de la esquina.",
  };
  for (const take of [A, long]) {
    for (const cut of ["film", "tall"] as const) {
      const { scrollTo } = beatsA(take, cut);
      expect(
        shot(timelineA(take, cut), "end").toMs - scrollTo,
      ).toBeGreaterThanOrEqual(readMs(take.answer));
    }
  }
});

test("every key goes down inside its cut", () => {
  for (const cut of ["film", "tall", "loop"] as const) {
    expect(beatsA(A, cut).keys[0]).toBeGreaterThanOrEqual(0);
    expect(beatsB(B, cut).talkKeys[0]).toBeGreaterThanOrEqual(0);
  }
});

test("in the tall cut the talk keys wait until Aedo has finished reading", () => {
  const { readEnd, talkKeysMove } = beatsB(B, "tall");
  expect(talkKeysMove.fromMs).toBeGreaterThanOrEqual(readEnd);
});

test("in the tall cut no string runs through the words being read", () => {
  // They stand where the caption is, which comes in with the voice.
  const { readKeysMove, readVoice } = beatsB(B, "tall");
  expect(readKeysMove.outMs).toBeLessThanOrEqual(readVoice + 100);
});

test("the camera reaches the card as the wait begins", () => {
  for (const cut of ["film", "tall", "loop"] as const) {
    const { keys, cameraFrom, cameraTo } = beatsA(A, cut);
    expect(cameraTo).toBe(shot(timelineA(A, cut), "wait").fromMs);
    expect(cameraTo - cameraFrom).toBe(500);
    // The chat is there long enough to see the card open beside the message.
    expect(cameraFrom - keys[2] - A.cardMs).toBeGreaterThanOrEqual(350);
  }
});

test("A's short cuts open with the pointer on its way to the message", () => {
  for (const cut of ["tall", "loop"] as const) {
    const { pointerFrom, pointerTo, keys } = beatsA(A, cut);
    expect(pointerFrom).toBeLessThan(0);
    expect(pointerTo).toBeGreaterThan(0);
    // The keys act on the message under it, so it is there first.
    expect(keys[0] - pointerTo).toBeGreaterThanOrEqual(100);
  }
});

test("the opening line is read, and gone, before a string crosses it", () => {
  for (const cut of ["film", "tall"] as const) {
    const { nowLeaves, keys } = beatsA(A, cut);
    expect(nowLeaves.fromMs).toBeGreaterThanOrEqual(readMs(LINES_A.arrive));
    expect(nowLeaves.toMs).toBeLessThanOrEqual(keys[0]);
  }
});

test("a tall cut sounds only what it shows, and its signature rings out", () => {
  for (const [cues, { totalMs }, signature] of [
    [cuesA(A, "tall"), timelineA(A, "tall"), beatsA(A, "tall").signature],
    [cuesB(B, "tall"), timelineB(B, "tall"), beatsB(B, "tall").signature],
  ] as const) {
    expect(cues.every((c) => c.atMs >= 0 && c.atMs < totalMs)).toBe(true);
    expect(cues.some((c) => c.atMs === signature)).toBe(true);
    expect(totalMs - signature).toBeGreaterThanOrEqual(2500);
  }
  expect(cuesA(A, "tall").some((c) => c.why === "typing")).toBe(false);
  expect(cuesB(B, "tall").some((c) => c.why.includes("last line"))).toBe(false);
});

test("a moment that never comes has not begun", () => {
  expect(startOf(timelineA(A, "tall"), "reply")).toBe(Infinity);
  expect(between(5000, Infinity, Infinity)).toBe(0);
});

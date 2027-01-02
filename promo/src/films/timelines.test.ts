import { expect, test } from "bun:test";
import { readMs, shot } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { linesA, SMALL_PRINT_A, timelineA } from "./a/timeline";
import { LINES_B, SMALL_PRINT_B, timelineB } from "./b/timeline";

// The storyboard's numbers belong to these waits, whatever the takes say later.
const draftA = { ...A, cardMs: 120, waitMs: 5000, answer: "A las nueve." };
const draftB = {
  ...B,
  readDelayMs: 400,
  readEndMs: 5500,
  releaseMs: 7000,
  workingMs: 1000,
  closingEndMs: 3200,
};

test("A keeps the storyboard's order, tightened after its first review", () => {
  const t = timelineA(draftA);
  expect(t.shots.map((s) => s.fromMs)).toEqual([
    0, 2500, 3500, 7500, 10300, 14500, 18000, 24800, 27200, 31100,
  ]);
  expect(t.totalMs).toBe(36900);
});

test("a longer real wait makes A longer", () => {
  expect(timelineA({ ...draftA, waitMs: 7000 }).totalMs).toBe(38900);
});

test("a wait over 6 s on screen stops the build", () => {
  expect(() => timelineA({ ...draftA, waitMs: 7001 })).toThrow(
    /record it again warm/,
  );
});

test("B keeps the storyboard's order, tightened after its first review", () => {
  const t = timelineB(draftB);
  expect(t.shots.map((s) => s.fromMs)).toEqual([
    0, 1500, 7500, 10100, 17100, 18100, 21400, 26900, 29400, 34700, 38100,
    40000,
  ]);
  expect(t.totalMs).toBe(48000);
});

test("B's keys come up when they really did, and work takes what it took", () => {
  const t = timelineB({ ...draftB, releaseMs: 5600, workingMs: 420 });
  const answer = shot(t, "answer");
  expect(answer.toMs - answer.fromMs).toBe(5600);
  const working = shot(t, "working");
  expect(working.toMs - working.fromMs).toBe(420);
});

test("a slow card is still seen before the camera leaves", () => {
  const press = shot(timelineA({ ...draftA, cardMs: 600 }), "press");
  expect(press.toMs - press.fromMs).toBe(1480);
});

test("a voice slow to start gets its whole wait, with the selection done", () => {
  const select = shot(timelineB({ ...draftB, readDelayMs: 1370 }), "select");
  expect(select.toMs).toBe(2470);
});

test("a voice slower than that has to be recorded again", () => {
  expect(() => timelineB({ ...draftB, readDelayMs: 1501 })).toThrow(
    /record it again warm/,
  );
});

test("a voice is never cut off", () => {
  const t = timelineB({ ...draftB, readEndMs: 7300, closingEndMs: 9000 });
  const read = shot(t, "read");
  expect(read.toMs - read.fromMs).toBe(7700);
  const closing = shot(t, "closing");
  expect(closing.toMs - closing.fromMs).toBeGreaterThan(9000 + 400);
});

test("no gaps, and every line can be read", () => {
  for (const [t, lines] of [
    [timelineA(draftA), linesA(draftA)],
    [timelineB(draftB), LINES_B],
    [timelineA(A), linesA(A)],
    [timelineB(B), LINES_B],
  ] as const) {
    expect(
      t.shots.reduce((end, s) => {
        expect(s.fromMs).toBe(end);
        return s.toMs;
      }, 0),
    ).toBe(t.totalMs);
    for (const [id, line] of Object.entries(lines)) {
      const s = shot(t, id);
      expect(s.toMs - s.fromMs).toBeGreaterThanOrEqual(readMs(line));
    }
  }
});

test("a shot that isn't there is an error, not an empty frame", () => {
  expect(() => shot(timelineA(draftA), "nope")).toThrow(/nope/);
});

test("what is staged is called that on the end card", () => {
  if (A.staged) {
    for (const lines of Object.values(SMALL_PRINT_A)) {
      expect(lines.join(" ")).toMatch(/Marta es una recreación/);
    }
  }
  if (B.staged) {
    for (const lines of Object.values(SMALL_PRINT_B)) {
      expect(lines.join(" ")).toMatch(/Sam is a re-creation/);
    }
  }
});

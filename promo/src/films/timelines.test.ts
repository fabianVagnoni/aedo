import { expect, test } from "bun:test";
import { readMs, shot } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { LINES_A, timelineA } from "./a/timeline";
import { LINES_B, timelineB } from "./b/timeline";

// The storyboard's numbers belong to these waits, whatever the takes say later.
const draftA = { ...A, waitMs: 5000 };
const draftB = {
  ...B,
  readEndMs: 5500,
  releaseMs: 7000,
  workingMs: 1000,
  closingEndMs: 3200,
};

test("A keeps the storyboard's order, tightened after its first review", () => {
  const t = timelineA(draftA);
  expect(t.shots.map((s) => s.fromMs)).toEqual([
    0, 2500, 3500, 7500, 10300, 14500, 18000, 20400, 23200,
  ]);
  expect(t.totalMs).toBe(29000);
});

test("a longer real wait makes A longer", () => {
  expect(timelineA({ ...draftA, waitMs: 7000 }).totalMs).toBe(31000);
});

test("a wait over 6 s on screen stops the build", () => {
  expect(() => timelineA({ ...draftA, waitMs: 7001 })).toThrow(
    /record it again warm/,
  );
});

test("B keeps the storyboard's order, tightened after its first review", () => {
  const t = timelineB(draftB);
  expect(t.shots.map((s) => s.fromMs)).toEqual([
    0, 1500, 7500, 10100, 17100, 18100, 21400, 23900, 25800,
  ]);
  expect(t.totalMs).toBe(33800);
});

test("B's keys come up when they really did, and work takes what it took", () => {
  const t = timelineB({ ...draftB, releaseMs: 5600, workingMs: 420 });
  const answer = shot(t, "answer");
  expect(answer.toMs - answer.fromMs).toBe(5600);
  const working = shot(t, "working");
  expect(working.toMs - working.fromMs).toBe(420);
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
    [timelineA(draftA), LINES_A],
    [timelineB(draftB), LINES_B],
    [timelineA(A), LINES_A],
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

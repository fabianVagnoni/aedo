import { expect, test } from "bun:test";
import { B } from "../../takes/b";
import { dictationAt } from "./dictation";

test("the pill stays put when the keys come up", () => {
  const before = dictationAt(B, B.releaseMs - 10);
  const after = dictationAt(B, B.releaseMs + 10);
  expect(before.mode).toBe("live");
  expect(after.mode).toBe("working");
  // Its age, or it would pop in again.
  expect(after.sinceMs - before.sinceMs).toBeCloseTo(20);
});

test("the pill opens for its first words, not before", () => {
  const first = B.live[0].atMs;
  expect(dictationAt(B, first - 1)).toMatchObject({
    openness: 0,
    committed: "",
    tentative: "",
  });
  expect(dictationAt(B, first + 2000)).toMatchObject({ openness: 1 });
});

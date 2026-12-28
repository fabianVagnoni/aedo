import { expect, test } from "bun:test";
import { A } from "./a";
import { B } from "./b";
import { checkTakeA, checkTakeB } from "./types";

test("the drafts are well formed", () => {
  expect(checkTakeA(A)).toEqual([]);
  expect(checkTakeB(B)).toEqual([]);
});

test("a final take names its source", () => {
  expect(checkTakeA({ ...A, final: true, source: null })).toContain(
    "final take without a source",
  );
  expect(checkTakeB({ ...B, final: true, source: null })).toContain(
    "final take without a source",
  );
});

test("times only go forward", () => {
  expect(
    checkTakeA({
      ...A,
      progress: [
        { atMs: 900, percent: 10 },
        { atMs: 400, percent: 20 },
      ],
    }),
  ).toContain("progress goes back in time");
  expect(checkTakeB({ ...B, live: [B.live[3], B.live[1]] })).toContain(
    "live goes back in time",
  );
});

test("the text can't land before the work is done", () => {
  expect(checkTakeA({ ...A, waitMs: 2000 })).toContain(
    "progress goes on after the text lands",
  );
});

test("only an um and a repeated word may drop", () => {
  const spoken = [
    { text: "Thursday,", atMs: 0, dropped: true },
    { text: "no", atMs: 300, dropped: false },
  ];
  expect(checkTakeB({ ...B, spoken })).toContain(
    '"Thursday," is not a filler or a repeated word',
  );
});

test("what was said minus what dropped is the reply", () => {
  expect(checkTakeB({ ...B, reply: "Something else." })).toContain(
    "reply does not match the spoken words",
  );
});

test("the words read out are the words on screen", () => {
  expect(checkTakeB({ ...B, samText: "Something else." })).toContain(
    "readWords do not match samText",
  );
  expect(checkTakeB({ ...B, closingText: "Something else." })).toContain(
    "closingWords do not match closingText",
  );
});

test("a final take has its voices", () => {
  expect(
    checkTakeB({ ...B, final: true, audio: { ...B.audio, read: null } }),
  ).toContain("final take without its read file");
});

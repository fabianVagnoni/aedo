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
  expect(checkTakeA({ ...A, waitMs: 1 })).toContain(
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

test("a take with nothing to show is refused", () => {
  expect(checkTakeA({ ...A, progress: [] })).toContain("no progress");
  expect(checkTakeB({ ...B, live: [] })).toContain(
    "no live words: set Aedo's overlay to Live",
  );
  expect(checkTakeB({ ...B, bars: [] })).toContain(
    "no bars: set Aedo's overlay to Live",
  );
  expect(checkTakeB({ ...B, workingMs: 0 })).toContain(
    "no time between the keys and the text",
  );
});

test("a take says when the card opened", () => {
  expect(checkTakeA({ ...A, cardMs: null as unknown as number })).toContain(
    "no cardMs: the wait would not count from the keys",
  );
  expect(checkTakeA({ ...A, cardMs: A.progress[0].atMs + 1 })).toContain(
    "progress starts before the card opens",
  );
});

test("the answer is in the message, and close to its end", () => {
  expect(checkTakeA({ ...A, answer: "" })).toContain(
    "the answer is not in the text",
  );
  expect(checkTakeA({ ...A, answer: "La cena es a las diez." })).toContain(
    "the answer is not in the text",
  );
  const more = (words: string) => ({
    ...A,
    text: `Hola. ${A.answer} ${words}`,
  });
  expect(checkTakeA(more("Venga, un beso."))).toEqual([]);
  expect(
    checkTakeA(more("Y otra cosa que te quería contar es que ayer vi a Luis.")),
  ).toContain("13 words come after the answer: end the message with it");
});

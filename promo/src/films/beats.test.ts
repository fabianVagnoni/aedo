import { expect, test } from "bun:test";
import { shot } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { beatsA } from "./a/beats";
import { timelineA } from "./a/timeline";
import { beatsB } from "./b/beats";
import { timelineB } from "./b/timeline";

const within = (ms: number, s: { fromMs: number; toMs: number }) =>
  ms >= s.fromMs && ms <= s.toMs;

test("the wait counts from the last key, as it was measured", () => {
  const beats = beatsA(A);
  expect(beats.keys).toHaveLength(3);
  expect(beats.landMs - beats.keys[2]).toBe(A.waitMs);
  expect(beats.landMs).toBe(shot(timelineA(A), "land").fromMs);
});

test("the last line can be read once the scroll stops", () => {
  const { scrollTo, underlineTo } = beatsA(A);
  const end = shot(timelineA(A), "end");
  expect(end.toMs - scrollTo).toBeGreaterThanOrEqual(2700);
  expect(underlineTo).toBeLessThan(end.toMs - 1500);
});

test("the answer is typed, sent, and left long enough to read", () => {
  const { click, typing, send } = beatsA(A);
  const reply = shot(timelineA(A), "reply");
  expect(typing).toHaveLength("A las nueve, perfecto.".length);
  expect(typing[0]).toBeGreaterThan(click);
  expect(send).toBeGreaterThan(typing.at(-1)!);
  expect(reply.toMs - send).toBeGreaterThanOrEqual(1500);
});

test("Aedo starts to read as long after the tap as it really did", () => {
  const beats = beatsB(B);
  const t = timelineB(B);
  expect(beats.readVoice).toBe(shot(t, "read").fromMs);
  expect(beats.readVoice - beats.readTap).toBe(B.readDelayMs);
  expect(beats.closingVoice - beats.closingTap).toBe(B.readDelayMs);
});

test("the talk keys go down with the ground and come up with the work", () => {
  const beats = beatsB(B);
  const t = timelineB(B);
  expect(beats.talkKeys[1]).toBe(shot(t, "answer").fromMs);
  expect(beats.release).toBe(shot(t, "working").fromMs);
});

test("a word drops for each one Aedo left out, inside its shot", () => {
  const { falls } = beatsB(B);
  expect(falls).toHaveLength(B.spoken.filter((w) => w.dropped).length);
  const written = shot(timelineB(B), "written");
  expect(falls.every((ms) => within(ms, written))).toBe(true);
});

test("the signature waits for Aedo to finish", () => {
  const { closingVoice, signature } = beatsB(B);
  expect(signature).toBeGreaterThan(closingVoice + B.closingEndMs);
});

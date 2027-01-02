import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { beatsA } from "./a/beats";
import { cuesA } from "./a/sound";
import { timelineA } from "./a/timeline";
import { beatsB } from "./b/beats";
import { cuesB } from "./b/sound";
import { timelineB } from "./b/timeline";

const voiced = {
  ...B,
  audio: { voice: "takes/v.wav", read: "takes/r.wav", closing: "takes/c.wav" },
};

test("every cue is inside its film and has its file", () => {
  for (const [cues, total] of [
    [cuesA(A), timelineA(A).totalMs],
    [cuesB(B), timelineB(B).totalMs],
  ] as const) {
    for (const cue of cues) {
      expect(cue.atMs).toBeGreaterThanOrEqual(0);
      expect(cue.toMs ?? cue.atMs).toBeLessThanOrEqual(total);
      expect(existsSync(`public/${cue.file}`)).toBe(true);
    }
  }
});

test("film A never plays the message", () => {
  expect(cuesA(A).every((cue) => cue.file.startsWith("sfx/"))).toBe(true);
});

test("one string for each key", () => {
  const plucksAt = (cues: ReturnType<typeof cuesA>, times: number[]) =>
    times.map(
      (ms) =>
        cues.filter((c) => c.atMs === ms && c.file.includes("pluck")).length,
    );
  expect(plucksAt(cuesA(A), beatsA(A).keys)).toEqual([1, 1, 1]);
  expect(plucksAt(cuesB(B), beatsB(B).readKeys)).toEqual([1, 1]);
  expect(plucksAt(cuesB(B), beatsB(B).closingKeys)).toEqual([1, 1]);
});

test("the answer goes with a key and its string, like the shortcut", () => {
  const { send } = beatsA(A);
  const heard = cuesA(A).filter((c) => c.atMs === send);
  expect(heard.map((c) => c.file).sort()).toEqual([
    "sfx/key-down.wav",
    "sfx/pluck-3.wav",
  ]);
});

test("nothing but the room is heard while the text is read", () => {
  const { landMs, scrollFrom, scrollTo, click } = beatsA(A);
  const heard = cuesA(A).filter((c) => !c.file.includes("room"));
  const silent = (from: number, to: number) =>
    heard.every((c) => c.atMs >= to || (c.toMs ?? c.atMs) <= from);
  expect(silent(landMs, scrollFrom)).toBe(true);
  expect(silent(scrollTo, click)).toBe(true);
});

test("the voices start where the picture says they do", () => {
  const beats = beatsB(voiced);
  const at = (file: string) => cuesB(voiced).find((c) => c.file === file)?.atMs;
  expect(at("takes/r.wav")).toBe(beats.readVoice);
  expect(at("takes/v.wav")).toBe(beats.talkKeys[1]);
  expect(at("takes/c.wav")).toBe(beats.closingVoice);
});

test("without its takes' voices, a film has its strings and the real one", () => {
  const draft = { ...B, audio: { voice: null, read: null, closing: null } };
  expect(cuesB(draft).filter((c) => c.file.startsWith("takes/"))).toHaveLength(
    1,
  );
  expect(cuesB(draft).length).toBeGreaterThan(8);
});

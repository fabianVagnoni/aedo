import type { Cue } from "../../kit/Mix";
import { startOf, type Cut } from "../../kit/timing";
import { DICTATION } from "../../takes/footage";
import type { TakeB } from "../../takes/types";
import { beatsB } from "./beats";
import { timelineB } from "./timeline";

/** Every sound in film B. The answer to Sam has a voice only if it was recorded. */
export function cuesB(take: TakeB, cut: Cut = "film"): Cue[] {
  const beats = beatsB(take, cut);
  const timeline = timelineB(take, cut);
  const { totalMs } = timeline;
  const cues: Cue[] = [];
  const cue = (atMs: number, sound: string, volume: number, why: string) =>
    cues.push({ atMs, file: `sfx/${sound}.wav`, volume, sharp: true, why });
  const voice = (atMs: number, file: string | null, why: string) => {
    if (file) cues.push({ atMs, file, volume: 1, sharp: false, why });
  };
  const tap = (keys: number[], upMs: number, why: string) => {
    keys.forEach((atMs, i) => {
      cue(atMs, "key-down", 0.28, `${why}, key ${i + 1}`);
      cue(atMs, `pluck-${i + 1}`, 0.6, `${why}, string ${i + 1}`);
    });
    cue(upMs, "key-up", 0.16, `${why}, keys up`);
  };

  cues.push({
    atMs: 0,
    toMs: totalMs,
    file: "sfx/room.wav",
    volume: 0.012,
    sharp: false,
    why: "a quiet room",
  });
  tap(beats.readKeys, beats.readTap, "read it");
  voice(beats.readVoice, take.audio.read, "Aedo reads Sam's message");

  beats.talkKeys.forEach((atMs, i) => {
    cue(atMs, "key-down", 0.28, `talk, key ${i + 1}`);
    cue(atMs, `low-${i + 1}`, 0.5, `talk, string ${i + 1}`);
  });
  const held = (atMs: number, toMs: number, which: string) => {
    cues.push({
      atMs,
      toMs,
      file: "sfx/hum.wav",
      volume: 0.035,
      sharp: false,
      why: `two strings hum while the ${which}keys are down`,
    });
    cue(toMs, "key-up", 0.2, `${which}keys up`);
    cue(toMs, "low-1", 0.4, `first ${which}string let go`);
    cue(toMs + 40, "low-2", 0.4, `second ${which}string let go`);
  };
  held(beats.talkKeys[1], beats.release, "");
  voice(beats.talkKeys[1], take.audio.voice, "the answer, spoken");
  beats.falls.forEach((atMs) => cue(atMs, "drop", 0.3, "a word falls"));

  held(startOf(timeline, "real"), beats.realRelease, "real ");
  voice(beats.realVoice, DICTATION.voice, "the real dictation, dubbed");

  cue(beats.namesString.toMs, "pluck-2", 0.55, "a string reaches the name");
  cue(beats.cloudCut, "pluck-3", 0.6, "a string strikes the cloud out");

  tap(beats.closingKeys, beats.closingTap, "read the last line");
  voice(beats.closingVoice, take.audio.closing, "Aedo reads its own line");
  cue(beats.deselect, "key-down", 0.12, "click, to let the line go");
  cue(beats.signature, "signature", 0.8, "signature");
  return cues.filter((c) => c.atMs < totalMs);
}

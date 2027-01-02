import type { Cue } from "../../kit/Mix";
import type { Cut } from "../../kit/timing";
import type { TakeA } from "../../takes/types";
import { beatsA } from "./beats";
import { timelineA } from "./timeline";

const TICKS = 9;

/** Every sound in film A. The voice message is not one of them. */
export function cuesA(take: TakeA, cut: Cut = "film"): Cue[] {
  const beats = beatsA(take, cut);
  const { totalMs } = timelineA(take, cut);
  const cues: Cue[] = [];
  const cue = (atMs: number, sound: string, volume: number, why: string) =>
    cues.push({
      atMs,
      file: `sfx/${sound}.wav`,
      volume,
      sharp: true,
      why,
    });
  const hold = (
    atMs: number,
    toMs: number,
    sound: string,
    volume: number,
    why: string,
  ) =>
    cues.push({
      atMs,
      toMs,
      file: `sfx/${sound}.wav`,
      volume,
      sharp: false,
      why,
    });

  hold(0, totalMs, "room", 0.012, "a quiet room");
  for (const [keys, landMs, which] of [
    [beats.keys, beats.landMs, ""],
    [beats.realKeys, beats.realText, "real "],
  ] as const) {
    keys.forEach((atMs, i) => {
      cue(atMs, "key-down", 0.28, `${which}key ${i + 1}`);
      cue(atMs, `pluck-${i + 1}`, 0.6, `${which}string ${i + 1}`);
    });
    hold(keys[2] + 500, landMs, "hold", 0.07, `the ${which}wait`);
  }
  scrollTicks(beats.scrollFrom, beats.scrollTo).forEach((atMs, i) =>
    cue(atMs, "tick", 0.16, `scroll ${i + 1}`),
  );
  cue(beats.click, "key-down", 0.2, "click on the reply box");
  beats.typing.forEach((atMs, i) =>
    cue(atMs, `type-${1 + ((i * 2) % 3)}`, 0.13 + 0.03 * (i % 2), "typing"),
  );
  cue(beats.send, "key-down", 0.28, "Intro");
  cue(beats.send, "pluck-3", 0.5, "sent");
  beats.slowNotes.forEach((atMs, i) =>
    cue(atMs, `pluck-${i + 1}`, 0.62 + 0.06 * i, `slow note ${i + 1}`),
  );
  cue(beats.cloudCut, "pluck-3", 0.6, "a string strikes the cloud out");
  cue(beats.signature, "signature", 0.8, "signature");
  return cues.filter((c) => c.atMs < totalMs);
}

/** A tick each time the text has moved as far again: slow, fast, slow. */
function scrollTicks(fromMs: number, toMs: number): number[] {
  return Array.from({ length: TICKS }, (_, i) => {
    const moved = (i + 0.5) / TICKS;
    // Where the scroll's ease in and out (scenes.tsx) has moved that far.
    const part =
      moved < 0.5 ? Math.cbrt(moved / 4) : 1 - Math.cbrt((1 - moved) * 2) / 2;
    return fromMs + part * (toMs - fromMs);
  });
}

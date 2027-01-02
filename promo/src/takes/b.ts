import type { TakeB, TimedWord } from "./types";

// Sam and the answer were written for the film. Aedo's two readings are real:
// 0.2.4 on an RTX 5070, on 2026-12-29, through the speakers.

const SAM =
  "Are you still coming tonight? Tell me when your train gets in, and I’ll keep you a seat.";
const CLOSING = "Free. No account. Your voice never leaves your PC.";
const SAID =
  "Hi Sam, um, the the train gets in at six. Could you make it a window seat?";
/** The "um," and the second "the". */
const DROPPED = [2, 4];
const RELEASE_MS = 7000;

/** When each word is heard in a reading, in ms from its start. */
const heard = (text: string, times: number[]): TimedWord[] =>
  text.split(" ").map((word, i) => ({ text: word, atMs: times[i] }));

/** Spreads the words over a time, longer words and stops taking longer. */
function spread(text: string, fromMs: number, toMs: number): TimedWord[] {
  const words = text.split(" ");
  const weights = words.map(
    (w) => 2 + w.length + (/[.?!]$/.test(w) ? 6 : /,$/.test(w) ? 3 : 0),
  );
  const total = weights.reduce((a, b) => a + b, 0);
  let before = 0;
  return words.map((word, i) => {
    const atMs = Math.round(fromMs + ((toMs - fromMs) * before) / total);
    before += weights[i];
    return { text: word, atMs };
  });
}

const said = spread(SAID, 700, 6500);

/** The pill settles a word once two more have come. */
const live = said.map((_, i) => {
  const words = said.slice(0, i + 1).map((w) => w.text);
  return {
    atMs: said[i].atMs + 380,
    committed: words.slice(0, -2).join(" "),
    tentative: words.slice(-2).join(" "),
  };
});

const bars = Array.from({ length: RELEASE_MS / 50 }, (_, i) => {
  const atMs = i * 50;
  const word = said.findLast((w) => w.atMs <= atMs);
  const since = word ? atMs - word.atMs : Infinity;
  const loud = since < 320 ? 0.35 + 0.5 * Math.sin((since / 320) * Math.PI) : 0;
  return {
    atMs,
    bars: Array.from({ length: 9 }, (_, b) => {
      const wobble = 0.5 + 0.5 * Math.sin(i * 0.9 + b * 2.1);
      return Math.min(1, 0.03 + loud * (0.35 + 0.65 * wobble));
    }),
  };
});

export const B: TakeB = {
  staged: true,
  source: null,
  samText: SAM,
  readDelayMs: 992,
  readWords: heard(
    SAM,
    [
      0, 80, 200, 550, 840, 1950, 2130, 2280, 2370, 2490, 2800, 3040, 4050,
      4130, 4370, 4570, 4680, 4740,
    ],
  ),
  readEndMs: 5200,
  spoken: said.map((w, i) => ({ ...w, dropped: DROPPED.includes(i) })),
  live,
  bars,
  releaseMs: RELEASE_MS,
  workingMs: 1000,
  workingKind: "transcribing",
  reply: "Hi Sam, the train gets in at six. Could you make it a window seat?",
  closingText: CLOSING,
  closingWords: heard(
    CLOSING,
    [0, 370, 600, 1880, 2020, 2460, 2820, 3080, 3220],
  ),
  closingEndMs: 3740,
  audio: {
    voice: null,
    read: "takes/read.wav",
    closing: "takes/closing.wav",
  },
};

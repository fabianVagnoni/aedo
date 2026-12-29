// A take is what Aedo really did in one recording: its words, its voice and its
// waits. The films show takes and nothing else.
export type Source = { appVersion: string; gpu: string; recordedOn: string };

export type TakeA = {
  /** False while the words or the times are still made up. */
  final: boolean;
  source: Source | null;
  text: string;
  /** The sentence that matters, word for word as it is in `text`. */
  answer: string;
  lengthSecs: number;
  /** From the keys going down to the card opening. */
  cardMs: number;
  /** From the keys going down to the text on the card. */
  waitMs: number;
  /** From the keys going down. */
  progress: { atMs: number; percent: number }[];
};

export type TimedWord = { text: string; atMs: number };

export type TakeB = {
  final: boolean;
  source: Source | null;
  samText: string;
  /** From the tap of the keys to the voice. */
  readDelayMs: number;
  /** From here to `readEndMs`, zero is the start of the voice. */
  readWords: TimedWord[];
  readEndMs: number;
  /** From here to `releaseMs`, zero is the keys going down. */
  spoken: (TimedWord & { dropped: boolean })[];
  live: { atMs: number; committed: string; tentative: string }[];
  bars: { atMs: number; bars: number[] }[];
  releaseMs: number;
  /** From the keys coming up to the text in the email. */
  workingMs: number;
  workingKind: "transcribing" | "polishing";
  reply: string;
  closingText: string;
  /** Zero is the start of the voice. */
  closingWords: TimedWord[];
  closingEndMs: number;
  /** Files in public/, null until they are recorded. `voice` starts when the
   *  keys go down, the other two with the voice. */
  audio: { voice: string | null; read: string | null; closing: string | null };
};

const FILLERS = new Set(["um", "umm", "uh", "uhh", "uhm", "er", "erm", "hmm"]);
/** The pill's bars (RecordingOverlay.tsx). */
const BARS = 9;

/** After the answer, as many words as still leave it in sight at the end. */
const GOODBYE_WORDS = 8;

/** Problems with a take, none when it is good. */
export function checkTakeA(t: TakeA): string[] {
  const problems = checkSource(t);
  if (!t.text.trim()) problems.push("no text");
  const answerAt = t.answer ? t.text.lastIndexOf(t.answer) : -1;
  if (answerAt < 0) problems.push("the answer is not in the text");
  else {
    const after = wordsOf(t.text.slice(answerAt + t.answer.length)).length;
    if (after > GOODBYE_WORDS) {
      problems.push(
        `${after} words come after the answer: end the message with it`,
      );
    }
  }
  if (!(t.lengthSecs > 0)) problems.push("no length");
  if (!(t.cardMs > 0)) {
    problems.push("no cardMs: the wait would not count from the keys");
  }
  if (!t.progress.length) problems.push("no progress");
  if (t.progress.some((p) => p.atMs < t.cardMs)) {
    problems.push("progress starts before the card opens");
  }
  problems.push(...checkOrder("progress", t.progress));
  if (t.progress.some((p) => p.percent < 0 || p.percent > 100)) {
    problems.push("progress outside 0 to 100");
  }
  if (t.progress.some((p) => p.atMs > t.waitMs)) {
    problems.push("progress goes on after the text lands");
  }
  return problems;
}

export function checkTakeB(t: TakeB): string[] {
  const problems = checkSource(t);
  for (const list of [
    "readWords",
    "spoken",
    "live",
    "bars",
    "closingWords",
  ] as const) {
    problems.push(...checkOrder(list, t[list]));
  }
  if (!t.live.length) {
    problems.push("no live words: set Aedo's overlay to Live");
  }
  if (!t.bars.length) problems.push("no bars: set Aedo's overlay to Live");
  if (!(t.workingMs > 0)) {
    problems.push("no time between the keys and the text");
  }
  for (const [name, file] of Object.entries(t.audio)) {
    if (t.final && !file) problems.push(`final take without its ${name} file`);
  }
  if (!sameWords(textOf(t.readWords), t.samText)) {
    problems.push("readWords do not match samText");
  }
  if (!sameWords(textOf(t.closingWords), t.closingText)) {
    problems.push("closingWords do not match closingText");
  }
  if (lastAt(t.readWords) >= t.readEndMs) problems.push("the reading is cut");
  if (lastAt(t.closingWords) >= t.closingEndMs) {
    problems.push("the closing line is cut");
  }
  if (lastAt(t.spoken) >= t.releaseMs) {
    problems.push("the keys come up before the last word");
  }
  t.spoken.forEach((word, i) => {
    if (!word.dropped) return;
    const [said] = wordsOf(word.text);
    const repeated =
      said === wordsOf(t.spoken[i + 1]?.text ?? "")[0] ||
      said === wordsOf(t.spoken[i - 1]?.text ?? "")[0];
    if (!FILLERS.has(said) && !repeated) {
      problems.push(`"${word.text}" is not a filler or a repeated word`);
    }
  });
  if (!sameWords(textOf(t.spoken.filter((w) => !w.dropped)), t.reply)) {
    problems.push("reply does not match the spoken words");
  }
  if (
    t.bars.some(
      ({ bars }) => bars.length !== BARS || bars.some((b) => b < 0 || b > 1),
    )
  ) {
    problems.push(`bars are not ${BARS} levels from 0 to 1`);
  }
  return problems;
}

function checkSource(t: { final: boolean; source: Source | null }): string[] {
  return t.final && !t.source ? ["final take without a source"] : [];
}

function checkOrder(name: string, list: { atMs: number }[]): string[] {
  return list.some((item, i) => i > 0 && item.atMs < list[i - 1].atMs)
    ? [`${name} goes back in time`]
    : [];
}

/** Without punctuation or capitals. */
function wordsOf(text: string): string[] {
  return (
    text
      .toLowerCase()
      .replaceAll("’", "'")
      .match(/[\p{L}\p{N}']+/gu) ?? []
  );
}

const sameWords = (a: string, b: string) =>
  wordsOf(a).join(" ") === wordsOf(b).join(" ");
const textOf = (words: TimedWord[]) => words.map((w) => w.text).join(" ");
const lastAt = (list: { atMs: number }[]) => list.at(-1)?.atMs ?? 0;

import type { Source, TimedWord } from "./types";

// Two real recordings of the owner's screen, cleaned by scripts/footage.py.
// Each moment is a frame of the clip in public/takes/, counted from 0.

type Footage = {
  file: string;
  fps: number;
  frames: number;
  width: number;
  height: number;
  source: Source;
};

const SOURCE: Source = {
  appVersion: "0.2.4",
  gpu: "RTX 5070",
  recordedOn: "2027-01-02",
};

/** Win+Alt+V on a voice message in WhatsApp Web. */
export const WHATSAPP = {
  file: "takes/whatsapp.mp4",
  fps: 30,
  frames: 181,
  width: 1728,
  height: 1290,
  source: SOURCE,
  lengthSecs: 32.9,
  /** Not on screen: Aedo's log puts WhatsApp's menu, which the recording
   *  shows in frame 22, 211 ms after the keys. */
  keys: 16,
  card: 24,
  text: 75,
  /** How its text starts. */
  says: "Los aedos eran en la antigua Grecia artistas que cantaban epopeyas",
  /** Where that is on the card once the text is there, in the clip's px. */
  marks: {
    strokes: [
      { x: 1191, y: 918, width: 439 },
      { x: 1191, y: 946, width: 177 },
    ],
    /** The rest of the words. */
    rest: [
      { x: 1373, y: 921, width: 330, height: 26 },
      { x: 1186, y: 949, width: 517, height: 166 },
    ],
    textBottom: 1110,
    /** The line above the card's second row. */
    divider: 1128,
  },
} satisfies Footage & Record<string, unknown>;

/** The end of a dictation into a comment on GitHub. */
export const DICTATION = {
  file: "takes/dictation.mp4",
  fps: 30,
  frames: 213,
  width: 1398,
  height: 400,
  source: SOURCE,
  /** An AI voice (scripts/dub.py): the person who dictated it asked not to be
   *  heard. It says the same words. */
  voice: "takes/dub.wav",
  /** The frame where that file starts. It ends a little before the keys come
   *  up, as the person did. */
  voiceFrame: 38,
  /** The keys come up: the pill stops listening. */
  release: 122,
  text: 143,
  says: "the different features of the aedo software.",
  /** Where that is in the box, and the words before it, in the clip's px. */
  marks: {
    strokes: [
      { x: 1033, y: 131, width: 306 },
      { x: 41, y: 162, width: 83 },
    ],
    rest: [{ x: 36, y: 102, width: 993, height: 32 }],
    /** The name alone, and the rest of what was said. */
    name: { x: 1294, y: 133, width: 46 },
    others: [{ x: 1029, y: 102, width: 261, height: 32 }],
  },
  /** What the same version of Aedo writes for the person's own voice when its
   *  list of words is the same but for this one, which it had read on the page.
   *  The AI voice comes out wrong too, as "IADO". Tried on 2027-01-02 on a copy
   *  of the app (README.md). */
  withoutScreen: "the different features of the Aidle software.",
  /** From here to `voiceEndMs`, zero is the start of the file. */
  words: [
    { text: "the", atMs: 60 },
    { text: "different", atMs: 210 },
    { text: "features", atMs: 500 },
    { text: "of", atMs: 1150 },
    { text: "the", atMs: 1240 },
    { text: "aedo", atMs: 1410 },
    { text: "software.", atMs: 1840 },
  ] as TimedWord[],
  voiceEndMs: 2560,
} satisfies Footage & Record<string, unknown>;

/** The top of the page the comment is on, from the same recording. Aedo reads
 *  this and the window's title. It leaves web addresses out, so the one in the
 *  browser's bar is not where it got the name. */
export const HEADING = {
  file: "takes/page.png",
  width: 440,
  height: 88,
  says: "fabianVagnoni / aedo",
  name: { x: 333, y: 62, width: 45 },
};

/** What each one is drawn on, to step words back. */
export const CARD_PAPER = "rgb(249 244 241)";
export const BOX_PAPER = "rgb(12 16 22)";

/** From one frame of a recording to another, at the speed it was recorded. */
export const footageMs = ({ fps }: { fps: number }, from: number, to: number) =>
  ((to - from) / fps) * 1000;

/** Problems with a recording's moments, none when they are good. */
export function checkFootage(
  { frames }: { frames: number },
  moments: number[],
): string[] {
  const problems: string[] = [];
  if (moments.some((m, i) => i > 0 && m <= moments[i - 1])) {
    problems.push("its moments go back in time");
  }
  if (moments.some((m) => m >= frames)) {
    problems.push("a moment is after its last frame");
  }
  return problems;
}

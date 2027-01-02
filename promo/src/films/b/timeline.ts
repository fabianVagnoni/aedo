import { inOrder, type Cut, type Timeline } from "../../kit/timing";
import { DICTATION, footageMs } from "../../takes/footage";
import type { TakeB } from "../../takes/types";

/** What the viewer has to read in each shot. */
export const LINES_B = {
  read: "Are you still coming tonight? Tell me when your train gets in, and I’ll keep you a seat.",
  lineRead: "Select, and it’s read.",
  written: "Hi Sam, um, the the train gets in at six…",
  lineWrite: "Speak, and it’s written.",
  local: "No cloud. It works offline.",
};

/** Under the comment, once its name is joined to the one on the page. */
export const NAMES_B = {
  line: "It checks your screen for names.",
  heard: "By ear alone, it wrote “Aidle”.",
};

/** Under the real comment box. The film joins it in the middle of a sentence. */
export const REAL_LABEL_B =
  "Real recording, not sped up. Dubbed by an AI voice.";
export const REAL_B = `…${DICTATION.says} ${REAL_LABEL_B}`;

const STAGED = "The chat with Sam is a re-creation.";
const MADE_WITH = "Built on Handy (MIT).";
/** Under the end card. The tall cut has no comment box. */
export const SMALL_PRINT_B = {
  // Short enough to end before the keys of the last shot.
  film: [
    `${STAGED} ${MADE_WITH}`,
    "The comment and Aedo’s voice are real, on a laptop with an RTX 5070.",
    "Dictation dubbed by AI. Checking the screen is off until you turn it on.",
  ],
  tall: [
    STAGED,
    "Aedo’s voice is real, from a laptop with an RTX 5070.",
    MADE_WITH,
  ],
};

/** The same for the tall cut, which has no big lines. */
export const LINES_B_TALL = {
  read: LINES_B.read,
  written: LINES_B.written,
  local: LINES_B.local,
  card: "Free. Your voice never leaves your PC. For Windows, at fabianvagnoni.github.io/aedo",
};

/** The end card's words, on screen from `card` to the end of the film. */
export const CARD_B =
  "Free. No account. Your voice never leaves your PC. fabianvagnoni.github.io/aedo";

export type ShotIdB =
  | "select"
  | "read"
  | "lineRead"
  | "answer"
  | "working"
  | "written"
  | "real"
  | "lineWrite"
  | "names"
  | "local"
  | "card"
  | "closing";

/** The first drag ends and the keys go down and up, before Aedo starts. */
const TO_TAP_MS = 1100;
/** A voice that takes longer than this to start is a cold one. */
const LONGEST_DELAY_MS = 1500;

/** Quiet after a voice, before the picture changes. */
export const AIR_MS = 400;
/** The talk keys come in, and wait to be pressed. */
export const TALK_KEYS_COME_MS = 770;
/** In the last shot: the pointer selects the line, then the keys go down. */
export const CLOSING_KEYS_MS = 1500;
/** In the real box: the frame it opens on, and how long the text stays alone. */
export const REAL_FROM_FRAME = 20;
const REAL_HOLD_MS = 1400;
/** The three notes at the very end, until the last has mostly rung out. */
const SIGNATURE_MS = 2500;

/** When Aedo starts to read in the last shot, from the start of that shot. */
export const closingVoiceMs = (take: TakeB) =>
  CLOSING_KEYS_MS + take.readDelayMs;

export function timelineB(take: TakeB, cut: Cut = "film"): Timeline {
  if (take.readDelayMs > LONGEST_DELAY_MS) {
    throw new Error(
      `The voice takes ${take.readDelayMs / 1000} s to start, over ${LONGEST_DELAY_MS / 1000}: record it again warm.`,
    );
  }
  const said = { answer: take.releaseMs, working: take.workingMs };
  const film: Record<ShotIdB, number> = {
    select: TO_TAP_MS + take.readDelayMs,
    read: Math.max(6000, take.readEndMs + AIR_MS),
    // The line, then the next keys come in.
    lineRead: 2600,
    // The keys go down on the first frame of `answer` and come up on its last.
    ...said,
    written: 3300,
    real: footageMs(DICTATION, REAL_FROM_FRAME, DICTATION.text) + REAL_HOLD_MS,
    lineWrite: 2500,
    names: 5300,
    local: 3400,
    card: 1900,
    closing: Math.max(
      8000,
      closingVoiceMs(take) + take.closingEndMs + AIR_MS + SIGNATURE_MS,
    ),
  };
  const tall: Partial<typeof film> = {
    select: film.select,
    // The next keys come in once Aedo has finished.
    read: take.readEndMs + AIR_MS + TALK_KEYS_COME_MS,
    ...said,
    written: film.written,
    local: 2800,
    card: 3600,
  };
  const loop: Partial<typeof film> = {
    // Still dark, with the keys coming in.
    lineRead: 600,
    ...said,
    written: 3000,
  };
  return inOrder({ film, tall, loop }[cut]);
}

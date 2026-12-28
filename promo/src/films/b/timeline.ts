import { inOrder, type Timeline } from "../../kit/timing";
import type { TakeB } from "../../takes/types";

/** What the viewer has to read in each shot. */
export const LINES_B = {
  read: "Are you still coming tonight? Tell me when your train gets in, and I’ll keep you a seat.",
  lineRead: "Select, and it’s read.",
  written: "Hi Sam, um, the the train gets in at six…",
  lineWrite: "Speak, and it’s written.",
  card: "Free. No account. Your voice never leaves your PC. fabianvagnoni.github.io/aedo",
};

export type ShotIdB =
  | "select"
  | "read"
  | "lineRead"
  | "answer"
  | "working"
  | "written"
  | "lineWrite"
  | "card"
  | "closing";

/** Quiet after a voice, before the picture changes. */
export const AIR_MS = 400;
/** In the last shot: the pointer selects the line, then the keys go down. */
export const CLOSING_KEYS_MS = 1500;
/** The three notes at the very end. */
const SIGNATURE_MS = 1500;

/** When Aedo starts to read in the last shot, from the start of that shot. */
export const closingVoiceMs = (take: TakeB) =>
  CLOSING_KEYS_MS + take.readDelayMs;

export function timelineB(take: TakeB): Timeline {
  const lengths: Record<ShotIdB, number> = {
    select: 2000,
    read: Math.max(6000, take.readEndMs + AIR_MS),
    lineRead: 2500,
    // The keys go down on its first frame and come up on its last.
    answer: take.releaseMs,
    working: take.workingMs,
    written: 4000,
    lineWrite: 2500,
    card: 4000,
    closing: Math.max(
      7000,
      closingVoiceMs(take) + take.closingEndMs + AIR_MS + SIGNATURE_MS,
    ),
  };
  return inOrder(lengths);
}

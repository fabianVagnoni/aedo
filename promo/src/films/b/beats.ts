import { startOf, type Cut } from "../../kit/timing";
import type { Move } from "../../kit/motion";
import type { TakeB } from "../../takes/types";
import {
  AIR_MS,
  CLOSING_KEYS_MS,
  TALK_KEYS_COME_MS,
  timelineB,
  type ShotIdB,
} from "./timeline";

/** A tap: both keys go down, then up. The app acts when they come up. */
const TAP_DOWN_MS = [130, 60];
const FALL_AFTER_MS = 350;
const FALL_GAP_MS = 250;
export const FALL_MS = 400;
const CLOSE_UP_MS = 350;
/** The keys take this long to come in, and wait this long to be pressed. */
const KEYS_IN_MS = 300;
const KEYS_WAIT_MS = 400;
/** The first talk key goes down this long before the second. */
const TALK_KEY_MS = TALK_KEYS_COME_MS - KEYS_IN_MS - KEYS_WAIT_MS;
/** A string has nearly stopped this long after its key. */
const RUNG_MS = 1100;
/** In the last shot the pointer arrives, then drags over the line. */
const DRAG_MS = { from: 600, to: 1150 };
/** The first drag, over Sam's message, has begun when the film does. */
const SELECT_MS = { from: -350, to: 650 };
/** After the last word the pointer clicks away, and goes. */
const CLICK_AWAY_MS = 150;
const POINTER_GOES_MS = 550;
const SIGNATURE_AFTER_MS = 350;

const keysMove = (pressMs: number, outMs: number): Move => ({
  fromMs: pressMs - KEYS_WAIT_MS - KEYS_IN_MS,
  inMs: pressMs - KEYS_WAIT_MS,
  outMs,
});

/** Every moment something happens in film B, in ms from its start. Picture and
 *  sound both read these. In a cut without the shot, it never happens. */
export function beatsB(take: TakeB, cut: Cut = "film") {
  const timeline = timelineB(take, cut);
  const at = (id: ShotIdB) => startOf(timeline, id);
  const readVoice = at("read");
  const readTap = readVoice - take.readDelayMs;
  const closingTap = at("closing") + CLOSING_KEYS_MS;
  const closingVoice = closingTap + take.readDelayMs;
  const closingEnd = closingVoice + take.closingEndMs;
  const dropped = take.spoken.filter((word) => word.dropped);
  const falls = dropped.map(
    (_, i) => at("written") + FALL_AFTER_MS + i * FALL_GAP_MS,
  );
  const allFallen = (falls.at(-1) ?? at("written")) + FALL_MS;
  const readKeys = TAP_DOWN_MS.map((ms) => readTap - ms);
  const talkKeys = [at("answer") - TALK_KEY_MS, at("answer")];
  const closingKeys = TAP_DOWN_MS.map((ms) => closingTap - ms);
  // In the tall cut the strings stand where the caption comes in.
  const readRungMs = cut === "tall" ? take.readDelayMs + 50 : RUNG_MS;
  const talkKeysMove = keysMove(talkKeys[0], at("working") + 700);
  const deselect = closingEnd + CLICK_AWAY_MS;
  return {
    selectFrom: SELECT_MS.from,
    selectTo: SELECT_MS.to,
    readKeys,
    // There from the first frame.
    readKeysMove: { fromMs: -1, inMs: 0, outMs: readTap + readRungMs },
    readTap,
    readVoice,
    readEnd: readVoice + take.readEndMs,
    talkKeys,
    lineReadEnd: talkKeysMove.fromMs,
    talkKeysMove,
    release: at("working"),
    falls,
    closeUp: { fromMs: allFallen, toMs: allFallen + CLOSE_UP_MS },
    pointerBack: at("closing"),
    dragFrom: at("closing") + DRAG_MS.from,
    dragTo: at("closing") + DRAG_MS.to,
    closingKeys,
    closingKeysMove: keysMove(closingKeys[0], closingTap + RUNG_MS),
    closingTap,
    closingVoice,
    closingEnd,
    deselect,
    pointerGone: deselect + POINTER_GOES_MS,
    // After Aedo has read the card, or on it where it doesn't.
    signature:
      closingEnd === Infinity
        ? at("card") + SIGNATURE_AFTER_MS
        : closingEnd + AIR_MS,
  };
}

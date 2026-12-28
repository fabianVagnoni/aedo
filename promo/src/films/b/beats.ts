import { shot } from "../../kit/timing";
import type { TakeB } from "../../takes/types";
import { AIR_MS, CLOSING_KEYS_MS, timelineB } from "./timeline";

/** A tap: both keys go down, then up. The app acts when they come up. */
const TAP_DOWN_MS = [130, 60];
/** The first talk key goes down this long before the second. */
const TALK_KEY_MS = 70;
const FALL_AFTER_MS = 900;
const FALL_GAP_MS = 250;
/** In the last shot the pointer arrives, then drags over the line. */
const DRAG_MS = { from: 600, to: 1150 };

/** Every moment something happens in film B, in ms from its start. Picture and
 *  sound both read these. */
export function beatsB(take: TakeB) {
  const timeline = timelineB(take);
  const at = (id: string) => shot(timeline, id).fromMs;
  const readVoice = at("read");
  const readTap = readVoice - take.readDelayMs;
  const closingTap = at("closing") + CLOSING_KEYS_MS;
  const closingVoice = closingTap + take.readDelayMs;
  const dropped = take.spoken.filter((word) => word.dropped);
  return {
    readKeys: TAP_DOWN_MS.map((ms) => readTap - ms),
    readTap,
    readVoice,
    talkKeys: [at("answer") - TALK_KEY_MS, at("answer")],
    release: at("working"),
    falls: dropped.map(
      (_, i) => at("written") + FALL_AFTER_MS + i * FALL_GAP_MS,
    ),
    dragFrom: at("closing") + DRAG_MS.from,
    dragTo: at("closing") + DRAG_MS.to,
    closingKeys: TAP_DOWN_MS.map((ms) => closingTap - ms),
    closingTap,
    closingVoice,
    signature: closingVoice + take.closingEndMs + AIR_MS,
  };
}

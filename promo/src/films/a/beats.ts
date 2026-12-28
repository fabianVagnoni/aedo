import { shot } from "../../kit/timing";
import type { TakeA } from "../../takes/types";
import { LINES_A, timelineA } from "./timeline";

/** The first two keys go down just before the third, as fingers do. The app
 *  acts on the third. */
const KEYS_BEFORE_MS = [150, 75, 0];
const SCROLL_MS = 1200;
const UNDERLINE_MS = { after: 200, takes: 500 };
/** The pointer's way to the reply box, then the typing. */
const TO_BOX_MS = 500;
const TYPE_AFTER_MS = 150;
const PER_LETTER_MS = 50;
const SEND_AFTER_MS = 180;
/** Between the three notes under the big line. */
const SLOW_NOTE_MS = 420;
const SIGNATURE_AFTER_MS = 350;

/** Every moment something happens in film A, in ms from its start. Picture and
 *  sound both read these. */
export function beatsA(take: TakeA) {
  const timeline = timelineA(take);
  const at = (id: string) => shot(timeline, id).fromMs;
  const click = at("reply") + TO_BOX_MS;
  const typing = Array.from(
    LINES_A.reply,
    (_, i) => click + TYPE_AFTER_MS + i * PER_LETTER_MS,
  );
  const scrollTo = at("end") + SCROLL_MS;
  return {
    keys: KEYS_BEFORE_MS.map((ms) => at("press") - ms),
    landMs: at("land"),
    scrollFrom: at("end"),
    scrollTo,
    underlineFrom: scrollTo + UNDERLINE_MS.after,
    underlineTo: scrollTo + UNDERLINE_MS.after + UNDERLINE_MS.takes,
    click,
    typing,
    send: typing[typing.length - 1] + SEND_AFTER_MS,
    slowNotes: [0, 1, 2].map((i) => at("line") + i * SLOW_NOTE_MS),
    lastString: at("safe"),
    signature: at("card") + SIGNATURE_AFTER_MS,
  };
}

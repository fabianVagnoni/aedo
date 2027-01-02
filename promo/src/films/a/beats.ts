import { startOf, type Cut } from "../../kit/timing";
import { footageMs, WHATSAPP } from "../../takes/footage";
import type { TakeA } from "../../takes/types";
import { LINES_A, SCROLL_MS, timelineA, type ShotIdA } from "./timeline";

/** The first two keys go down just before the third, as fingers do. The app
 *  acts on the third. */
const KEYS_BEFORE_MS = [150, 75, 0];
const CAMERA_MS = 500;
/** When the pointer is on the message, or this long before the first key if
 *  that is sooner. The short cuts open with it already on its way. The film
 *  leaves the question alone first: the answer means nothing without it. */
const POINTER_MS = {
  takes: 1100,
  there: { film: 1900, tall: 900, loop: 900 },
  beforeKeys: 150,
};
const NOW_LEAVES_MS = 100;
const UNDERLINE_MS = { after: 200, takes: 500 };
/** The pointer's way to the reply box, then the typing. */
const TO_BOX_MS = 500;
const TYPE_AFTER_MS = 150;
const PER_LETTER_MS = 50;
const SEND_AFTER_MS = 180;
/** In the real chat. Its keys come up, its strings ring out, and only then
 *  does the film speak where they were. */
const REAL_KEYS_HELD_MS = 200;
const REAL_RING_MS = 900;
/** The camera: from just before the card moves to its place, until it is there
 *  and waiting. In frames of the recording. */
const REAL_CAMERA = { from: 33, to: 61 };
const REAL_UNDERLINE_MS = { after: 500, takes: 600 };
/** Between the three notes under the big line. */
const SLOW_NOTE_MS = 420;
const SIGNATURE_AFTER_MS = 350;
/** The cloud is seen, then struck out. After that, the rest is said. */
export const CLOUD_MS = { cut: 450, second: 800 };

/** Every moment something happens in film A, in ms from its start. Picture and
 *  sound both read these. In a cut without the shot, it never happens. */
export function beatsA(take: TakeA, cut: Cut = "film") {
  const timeline = timelineA(take, cut);
  const at = (id: ShotIdA) => startOf(timeline, id);
  const click = at("reply") + TO_BOX_MS;
  const typing = Array.from(
    LINES_A.reply,
    (_, i) => click + TYPE_AFTER_MS + i * PER_LETTER_MS,
  );
  const scrollTo = at("end") + SCROLL_MS[cut];
  const keys = KEYS_BEFORE_MS.map((ms) => at("press") - ms);
  const pointerTo = Math.min(
    POINTER_MS.there[cut],
    keys[0] - POINTER_MS.beforeKeys,
  );
  const real = (frame: number) => at("real") + footageMs(WHATSAPP, 0, frame);
  const realText = real(WHATSAPP.text);
  const realPress = real(WHATSAPP.keys);
  return {
    pointerFrom: pointerTo - POINTER_MS.takes,
    pointerTo,
    keys,
    // The first string would run through the opening line.
    nowLeaves: { fromMs: keys[0] - NOW_LEAVES_MS, toMs: keys[0] },
    // From the chat to the card.
    cameraFrom: at("wait") - CAMERA_MS,
    cameraTo: at("wait"),
    landMs: at("land"),
    scrollFrom: at("end"),
    scrollTo,
    underlineFrom: scrollTo + UNDERLINE_MS.after,
    underlineTo: scrollTo + UNDERLINE_MS.after + UNDERLINE_MS.takes,
    toBoxFrom: at("reply"),
    click,
    typing,
    send: typing[typing.length - 1] + SEND_AFTER_MS,
    realFrom: real(0),
    realKeys: KEYS_BEFORE_MS.map((ms) => realPress - ms),
    realKeysUp: realPress + REAL_KEYS_HELD_MS,
    realStringsGone: realPress + REAL_RING_MS,
    realHeard: realPress + REAL_RING_MS,
    realCard: real(WHATSAPP.card),
    realCameraFrom: real(REAL_CAMERA.from),
    realCameraTo: real(REAL_CAMERA.to),
    realText,
    realUnderlineFrom: realText + REAL_UNDERLINE_MS.after,
    realUnderlineTo:
      realText + REAL_UNDERLINE_MS.after + REAL_UNDERLINE_MS.takes,
    slowNotes: [0, 1, 2].map((i) => at("line") + i * SLOW_NOTE_MS),
    cloudCut: at("safe") + CLOUD_MS.cut,
    localSecond: at("safe") + CLOUD_MS.second,
    signature: at("card") + SIGNATURE_AFTER_MS,
  };
}

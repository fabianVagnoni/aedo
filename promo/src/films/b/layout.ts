import type { View } from "../../kit/Clip";
import type { EndCardLayout } from "../../kit/EndCard";
import type { MailLayout } from "../../kit/MailWindow";

/** Where everything in film B goes, in frame px. */
export type LayoutB = {
  /** Over the email, clear of every string. */
  mark: { x: number; y: number; height: number };
  mail: MailLayout;
  /** The drag that selects Sam's message. */
  drag: { from: { x: number; y: number }; to: { x: number; y: number } };
  /** The message stays at the top. Under it, the film speaks. */
  caption: { x: number; y: number; size: number; width?: number };
  label: { x: number; y: number };
  keys: { y: number; size: number; readX: number; talkX: number };
  /** Aedo's pill, times real size: its smallest words must be read on a phone.
   *  Then its lower edge. */
  reading: { scale: number; bottom: number };
  /** The live one, and how far it is from the right. */
  live: { scale: number; bottom: number; right: number };
  said: { x: number; y: number; size: number };
  /** The real comment box, and its caption right of the keys' strings. Only the
   *  wide film has it. */
  real: {
    window: { left: number; top: number; width: number; height: number };
    view: View;
    caption: { x: number; y: number; size: number; width: number };
    label: { x: number; y: number };
    /** Close on the name in the comment, under the same name on its page. */
    names: {
      window: { left: number; top: number; width: number; height: number };
      view: View;
      heading: {
        left: number;
        top: number;
        width: number;
        height: number;
        scale: number;
      };
      string: { x: number; fromY: number; toY: number };
      line: { x: number; y: number; size: number };
      heard: { x: number; y: number; size: number };
    };
  } | null;
  local: {
    cloud: { x: number; y: number; width: number };
    first: { x: number; y: number; size: number };
    second: { x: number; y: number; size: number };
  };
  end: EndCardLayout;
};

export const WIDE_B: LayoutB = {
  mark: { x: 866, y: 26, height: 58 },
  mail: {
    left: 120,
    top: 110,
    width: 1680,
    part: 224,
    avatar: 44,
    text: { left: 184, top: 32, width: 1440, size: 57, lineHeight: 80 },
  },
  drag: { from: { x: 304, y: 184 }, to: { x: 1094, y: 278 } },
  caption: { x: 120, y: 396, size: 112 },
  label: { x: 120, y: 960 },
  keys: { y: 857, size: 140, readX: 1498, talkX: 120 },
  reading: { scale: 3.36, bottom: 770 },
  live: { scale: 3.36, bottom: 980, right: 120 },
  said: { x: 120, y: 748, size: 84 },
  // Where the email was, as wide.
  real: {
    window: { left: 120, top: 110, width: 1680, height: 480 },
    view: { x: 0, y: 0, scale: 1680 / 1398 },
    caption: { x: 500, y: 640, size: 112, width: 1340 },
    label: { x: 506, y: 926 },
    names: {
      window: { left: 120, top: 396, width: 1680, height: 292 },
      view: { x: 558, y: 66, scale: 2 },
      heading: { left: 926, top: 110, width: 874, height: 176, scale: 2 },
      string: { x: 1637, fromY: 242, toY: 468 },
      line: { x: 120, y: 742, size: 112 },
      heard: { x: 120, y: 890, size: 72 },
    },
  },
  local: {
    cloud: { x: 1250, y: 300, width: 550 },
    first: { x: 120, y: 330, size: 165 },
    second: { x: 120, y: 520, size: 148 },
  },
  end: { top: 112, line: 318, address: 468, smallPrint: 900, broken: false },
};

/** Everything to read between 220 and 1520: the apps' buttons cover the rest. */
export const TALL_B: LayoutB = {
  mark: { x: 439, y: 234, height: 60 },
  mail: {
    left: 40,
    top: 326,
    width: 1000,
    part: 276,
    avatar: 32,
    text: { left: 156, top: 28, width: 820, size: 53, lineHeight: 72 },
  },
  drag: { from: { x: 196, y: 398 }, to: { x: 590, y: 552 } },
  caption: { x: 48, y: 650, size: 96, width: 984 },
  label: { x: 48, y: 1190 },
  keys: { y: 1300, size: 200, readX: 618, talkX: 40 },
  reading: { scale: 3, bottom: 1130 },
  live: { scale: 2.5, bottom: 1230, right: 44 },
  said: { x: 48, y: 980, size: 56 },
  real: null,
  local: {
    cloud: { x: 48, y: 800, width: 620 },
    first: { x: 48, y: 400, size: 130 },
    second: { x: 48, y: 550, size: 130 },
  },
  end: { top: 430, line: 330, address: 590, smallPrint: 1330, broken: true },
};

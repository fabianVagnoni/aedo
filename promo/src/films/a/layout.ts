import type { ChatLayout } from "../../kit/ChatWindow";
import type { View } from "../../kit/Clip";
import type { EndCardLayout } from "../../kit/EndCard";

/** Words broken to fit. */
type Lines = { x: number; y: number; size: number; lines: string[] };

/** Where everything in film A goes, in frame px. */
export type LayoutA = {
  /** "Ahora no puedes escucharlo." */
  now: Lines;
  /** The film's name, where nothing else says it. */
  mark: { x: number; y: number; height: number };
  keys: { x: number; y: number; size: number };
  chat: ChatLayout;
  /** Onto the message: the shortcut takes the one under the pointer. */
  pointer: { from: { x: number; y: number }; to: { x: number; y: number } };
  /** The key that sends the reply. */
  intro: { x: number; y: number; size: number } | null;
  /** In the reply box, clear of what is typed. */
  inBox: { x: number; y: number } | null;
  /** Beside the message, times real size: big enough to see what it is. */
  smallCard: number;
  /** Close up, big enough to read on a phone. Its upper edge while it waits
   *  and once the text is there, then its lower edge at the last line. */
  card: {
    x: number;
    scale: number;
    waitTop: number;
    landTop: number;
    endBottom: number;
  };
  /** The real recording in its window, what the film says beside it, and the
   *  camera: on the whole chat, then on Aedo's card. */
  real: {
    window: {
      left: number;
      top: number;
      width: number;
      height: number;
      borderRadius: string;
    };
    from: View;
    to: View;
    heard: Lines;
    written: Lines;
    label: Lines;
  };
  reciterX: number;
  motto: { x: number; y: number; size: number };
  /** The cloud, struck out, and what it means. */
  safe: {
    cloud: { x: number; y: number; width: number };
    local: Lines;
    rest: Lines | null;
  };
  end: EndCardLayout;
};

export const WIDE_A: LayoutA = {
  now: {
    x: 80,
    y: 140,
    size: 98,
    lines: ["Ahora", "no puedes", "escucharlo."],
  },
  // As in film B.
  mark: { x: 866, y: 26, height: 58 },
  keys: { x: 80, y: 850, size: 150 },
  chat: {
    left: 606,
    top: 96,
    bottom: 1120,
    voice: { left: 650, top: 548, width: 540, height: 164 },
    bars: 34,
    textSize: 52,
    replyBox: { left: 650, top: 944, width: 1220, height: 92 },
  },
  pointer: { from: { x: 1420, y: 890 }, to: { x: 780, y: 672 } },
  intro: { x: 228, y: 850, size: 150 },
  inBox: { x: 1330, y: 992 },
  smallCard: 1.8,
  card: { x: 168, scale: 4.4, waitTop: 250, landTop: 110, endBottom: 894 },
  // Where the drawn chat was a moment ago.
  real: {
    window: {
      left: 606,
      top: 96,
      width: 1340,
      height: 1010,
      borderRadius: "22px 0 0 0",
    },
    from: { x: 585, y: 433, scale: 1.15 },
    to: { x: 1047, y: 616, scale: 1.93 },
    heard: { x: 80, y: 150, size: 90, lines: ["33 segundos", "de audio,"] },
    written: { x: 80, y: 341, size: 90, lines: ["escritos", "en 2."] },
    label: {
      x: 80,
      y: 650,
      size: 42,
      lines: ["Grabación real,", "sin acelerar"],
    },
  },
  reciterX: 50,
  motto: { x: 780, y: 440, size: 148 },
  safe: {
    cloud: { x: 1330, y: 300, width: 470 },
    local: {
      x: 120,
      y: 330,
      size: 128,
      lines: ["Tus audios no salen", "de tu ordenador."],
    },
    rest: {
      x: 120,
      y: 660,
      size: 72,
      lines: ["Sin nube. Sin cuenta. Gratis."],
    },
  },
  end: {
    top: 150,
    line: 318,
    address: 452,
    needs: 556,
    smallPrint: 960,
    broken: false,
  },
};

/** Everything to read between 220 and 1520: the apps' buttons cover the rest. */
export const TALL_A: LayoutA = {
  now: { x: 60, y: 326, size: 122, lines: ["Ahora no puedes", "escucharlo."] },
  // Right of the last string.
  mark: { x: 818, y: 234, height: 60 },
  keys: { x: 60, y: 1300, size: 200 },
  chat: {
    left: 40,
    top: 640,
    bottom: 1240,
    voice: { left: 72, top: 968, width: 410, height: 150 },
    bars: 18,
    textSize: 42,
    replyBox: null,
  },
  pointer: { from: { x: 760, y: 1190 }, to: { x: 210, y: 1084 } },
  intro: null,
  inBox: null,
  smallCard: 1.5,
  card: { x: 50, scale: 2.72, waitTop: 620, landTop: 390, endBottom: 1369 },
  real: {
    window: {
      left: 40,
      top: 570,
      width: 1060,
      height: 630,
      borderRadius: "22px 0 0 22px",
    },
    from: { x: 572, y: 573, scale: 0.9 },
    to: { x: 1133, y: 757, scale: 1.75 },
    heard: { x: 60, y: 326, size: 100, lines: ["33 segundos de audio,"] },
    written: { x: 60, y: 432, size: 100, lines: ["escritos en 2."] },
    label: {
      x: 60,
      y: 1222,
      size: 42,
      lines: ["Grabación real, sin acelerar"],
    },
  },
  reciterX: 110,
  motto: { x: 60, y: 360, size: 140 },
  safe: {
    cloud: { x: 60, y: 900, width: 620 },
    local: {
      x: 60,
      y: 360,
      size: 140,
      lines: ["Tus audios", "no salen de", "tu ordenador."],
    },
    rest: null,
  },
  end: { top: 430, line: 330, address: 590, smallPrint: 1330, broken: true },
};

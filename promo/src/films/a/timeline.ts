import { inOrder, readMs, type Cut, type Timeline } from "../../kit/timing";
import { footageMs, WHATSAPP } from "../../takes/footage";
import type { TakeA } from "../../takes/types";

/** What the film itself says in each shot. */
export const LINES_A = {
  arrive: "Ahora no puedes escucharlo.",
  reply: "A las nueve, perfecto.",
  line: "No lo escuches. Léelo.",
  safe: "Tus audios no salen de tu ordenador. Sin nube. Sin cuenta. Gratis.",
  card: "También escribe lo que dictas y te lee lo que seleccionas. fabianvagnoni.github.io/aedo Mensajes de WhatsApp Web, en Chrome y Edge.",
};

/** The same for the tall cut. Its card says the rest of `safe`. */
const LINES_A_TALL = {
  arrive: LINES_A.arrive,
  line: LINES_A.line,
  safe: "Tus audios no salen de tu ordenador.",
  card: "Gratis. Todo ocurre en tu ordenador. Para Windows, en fabianvagnoni.github.io/aedo",
};

/** Beside the real chat. Its figures are the recording's (real.test.ts). */
export const REAL_A = {
  heard: "33 segundos de audio,",
  written: "escritos en 2.",
  label: "Grabación real, sin acelerar",
};

const NEEDS = "Mensajes de WhatsApp Web, en Chrome y Edge.";
const STAGED = "La conversación con Marta es una recreación.";
const RECORDED = "La otra es real, en un portátil con RTX 5070.";
const MADE_WITH = "Basado en Handy (MIT). Sin relación con WhatsApp ni Meta.";
/** Under the end card. The tall one's is big enough to hold what it needs. */
export const SMALL_PRINT_A = {
  film: [`${STAGED} ${RECORDED}`, MADE_WITH],
  tall: [NEEDS, STAGED, RECORDED, MADE_WITH],
};
export const NEEDS_A = NEEDS;

/** Enough of the message to see what it is. */
const OPENING_WORDS = 7;

/** What the viewer has to read in each shot, with the message's own words. */
export function linesA(take: TakeA, cut: "film" | "tall" = "film") {
  return {
    ...(cut === "tall" ? LINES_A_TALL : LINES_A),
    land: take.text.split(/\s+/).slice(0, OPENING_WORDS).join(" "),
    end: take.answer,
  };
}

export type ShotIdA =
  | "arrive"
  | "press"
  | "wait"
  | "land"
  | "end"
  | "reply"
  | "real"
  | "line"
  | "safe"
  | "card";

/** The chat stays this long once the card has opened beside the message. */
const CARD_SEEN_MS = 880;
/** In `end`, before the answer can be read. */
export const SCROLL_MS = { film: 1200, tall: 900, loop: 900 };
const LONGEST_WAIT_MS = 6000;
/** The real text, with the figure beside it and its sentence underlined. */
const REAL_HOLD_MS = 4300;

export function timelineA(take: TakeA, cut: Cut = "film"): Timeline {
  const press = take.cardMs + CARD_SEEN_MS;
  const wait = take.waitMs - press;
  const answerMs = readMs(take.answer);
  // From the recording's first frame.
  const real = footageMs(WHATSAPP, 0, WHATSAPP.text) + REAL_HOLD_MS;
  if (wait > LONGEST_WAIT_MS) {
    throw new Error(
      `The wait takes ${wait / 1000} s on screen, over ${LONGEST_WAIT_MS / 1000}: record it again warm. If it stays this long, cut it and say so in the film.`,
    );
  }
  if (wait <= 0) {
    throw new Error("The text landed before the camera reached the card.");
  }
  const film: Record<ShotIdA, number> = {
    arrive: 2500,
    press,
    wait,
    land: 2800,
    end: SCROLL_MS.film + Math.max(3000, answerMs),
    reply: 3500,
    real,
    line: 2400,
    safe: 3900,
    card: 5800,
  };
  const tall: Partial<typeof film> = {
    arrive: 2050,
    press,
    wait,
    land: 2550,
    end: SCROLL_MS.tall + Math.max(2800, answerMs),
    real,
    line: 1900,
    safe: 2800,
    card: 3300,
  };
  // Seen again and again, so it need not leave time to read everything.
  const loop: Partial<typeof film> = {
    arrive: 400,
    press,
    wait,
    land: 2000,
    end: 3000,
  };
  return inOrder({ film, tall, loop }[cut]);
}

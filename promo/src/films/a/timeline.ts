import { inOrder, type Cut, type Timeline } from "../../kit/timing";
import type { TakeA } from "../../takes/types";

/** What the viewer has to read in each shot. */
export const LINES_A = {
  arrive: "Ahora no puedes escucharlo.",
  land: "Hola, perdona que te mande un audio",
  end: "Total, que la cena es a las nueve.",
  reply: "A las nueve, perfecto.",
  line: "No lo escuches. Léelo.",
  safe: "Gratis. Sin cuenta. Todo ocurre en tu ordenador.",
  card: "También escribe lo que dictas y te lee lo que seleccionas. fabianvagnoni.github.io/aedo Mensajes de WhatsApp Web, en Chrome y Edge.",
};

/** The same for the tall cut. Its card also says what `safe` says. */
export const LINES_A_TALL = {
  arrive: LINES_A.arrive,
  land: LINES_A.land,
  end: LINES_A.end,
  line: LINES_A.line,
  card: "Gratis. Todo ocurre en tu ordenador. Para Windows, en fabianvagnoni.github.io/aedo",
};

export type ShotIdA =
  | "arrive"
  | "press"
  | "wait"
  | "land"
  | "end"
  | "reply"
  | "line"
  | "safe"
  | "card";

/** The part of the wait that the chat still shows. */
const PRESS_MS = 1000;
const LONGEST_WAIT_MS = 6000;

export function timelineA(take: TakeA, cut: Cut = "film"): Timeline {
  const wait = take.waitMs - PRESS_MS;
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
    press: PRESS_MS,
    wait,
    land: 2800,
    end: 4200,
    reply: 3500,
    line: 2400,
    safe: 2800,
    card: 5800,
  };
  const tall: Partial<typeof film> = {
    arrive: 2050,
    press: PRESS_MS,
    wait,
    land: 2550,
    end: 3700,
    line: 1900,
    card: 3300,
  };
  // Seen again and again, so it need not leave time to read everything.
  const loop: Partial<typeof film> = {
    arrive: 400,
    press: PRESS_MS,
    wait,
    land: 2000,
    end: 3000,
  };
  return inOrder({ film, tall, loop }[cut]);
}

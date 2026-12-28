import { inOrder, type Timeline } from "../../kit/timing";
import type { TakeA } from "../../takes/types";

/** What the viewer has to read in each shot. */
export const LINES_A = {
  arrive: "Ahora no puedes escucharlo.",
  land: "Hola, perdona que te mande un audio",
  end: "Total, que la cena es a las nueve.",
  reply: "A las nueve, perfecto.",
  line: "No lo escuches. Léelo.",
  safe: "Gratis. Sin cuenta. Todo ocurre en tu ordenador.",
  card: "También escribe lo que dices y lee lo que seleccionas. fabianvagnoni.github.io/aedo",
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

export function timelineA(take: TakeA): Timeline {
  const wait = take.waitMs - PRESS_MS;
  if (wait > LONGEST_WAIT_MS) {
    throw new Error(
      `The wait takes ${wait / 1000} s on screen, over ${LONGEST_WAIT_MS / 1000}: record it again warm. If it stays this long, cut it and say so in the film.`,
    );
  }
  if (wait <= 0) {
    throw new Error("The text landed before the camera reached the card.");
  }
  const lengths: Record<ShotIdA, number> = {
    arrive: 2500,
    press: PRESS_MS,
    wait,
    land: 3500,
    end: 4000,
    reply: 3500,
    line: 3000,
    safe: 3500,
    card: 5000,
  };
  return inOrder(lengths);
}

import { LayoutProbe } from "../kit/LayoutProbe";
import { shot, type Cut } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import type { TakeA } from "../takes/types";
import { SceneA } from "./a/scenes";
import { timelineA, type ShotIdA } from "./a/timeline";
import { SceneB } from "./b/scenes";
import { timelineB, type ShotIdB } from "./b/timeline";

/** The moment that shows each shot best, in ms from its start, or from its end
 *  when negative. */
const BEST_A: Record<ShotIdA, number> = {
  arrive: 0,
  press: 450,
  wait: 2300,
  land: 0,
  end: -1,
  reply: -1,
  real: -1,
  line: 1000,
  safe: -1,
  card: 0,
};
const BEST_B: Record<ShotIdB, number> = {
  select: -250,
  read: 2000,
  lineRead: 0,
  answer: -1000,
  working: 500,
  written: 680,
  real: -1,
  lineWrite: 0,
  names: -1,
  local: -1,
  card: 0,
  closing: 3600,
};

export type StillProps = {
  film: "a" | "b";
  cut: Cut;
  id: string;
  /** Film A with a message of this many words. Null keeps the take's. */
  words: number | null;
  probe: boolean;
};

/** One finished frame of one shot. */
export const Still: React.FC<
  StillProps & { width: number; height: number }
> = ({ film, cut, id, words, probe, width, height }) => {
  const frame = { width, height };
  const take = words ? { ...A, text: lengthen(A, words) } : A;
  const best = film === "a" ? BEST_A[id as ShotIdA] : BEST_B[id as ShotIdB];
  const { fromMs, toMs } = shot(
    film === "a" ? timelineA(take, cut) : timelineB(B, cut),
    id,
  );
  const ms = best < 0 ? toMs + best : fromMs + best;
  return (
    <div style={{ position: "absolute", ...frame }}>
      {film === "a" ? (
        <SceneA id={id as ShotIdA} ms={ms} take={take} cut={cut} {...frame} />
      ) : (
        <SceneB id={id as ShotIdB} ms={ms} take={B} cut={cut} {...frame} />
      )}
      {probe && <LayoutProbe {...frame} />}
    </div>
  );
};

/** The same message, cut or repeated to a number of words, with its own end
 *  from the answer on. */
function lengthen({ text, answer }: TakeA, count: number): string {
  const end = text.lastIndexOf(answer);
  const words = text.slice(0, end).trim().split(/\s+/);
  const tail = text.slice(end).split(/\s+/);
  const body = Array.from(
    { length: count - tail.length },
    (_, i) => words[i % words.length],
  );
  return [...body, ...tail].join(" ");
}

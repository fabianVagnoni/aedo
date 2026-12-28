import { BigLine } from "../kit/BigLine";
import { CLAY } from "../kit/brand";
import { Ground } from "../kit/Ground";
import { LayoutProbe } from "../kit/LayoutProbe";
import { Reciter } from "../kit/Reciter";
import { shot } from "../kit/timing";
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
  press: 600,
  wait: 2300,
  land: 0,
  end: -1,
  reply: -1,
  line: 900,
  safe: 0,
  card: 0,
};
const BEST_B: Record<ShotIdB, number> = {
  select: -200,
  read: 1000,
  lineRead: 0,
  answer: -1000,
  working: 500,
  written: 1230,
  lineWrite: 0,
  card: 0,
  closing: 3600,
};

export type StillProps = {
  film: "a" | "b";
  id: string;
  /** Film A with a message of this many words. Null keeps the take's. */
  words: number | null;
  probe: boolean;
};

/** One finished frame of one shot. */
export const Still: React.FC<
  StillProps & { width: number; height: number }
> = ({ film, id, words, probe, width, height }) => {
  const frame = { width, height };
  const take = words ? { ...A, text: lengthen(A, words) } : A;
  const best = film === "a" ? BEST_A[id as ShotIdA] : BEST_B[id as ShotIdB];
  const { fromMs, toMs } = shot(
    film === "a" ? timelineA(take) : timelineB(B),
    id,
  );
  const ms = best < 0 ? toMs + best : fromMs + best;
  return (
    <div style={{ position: "absolute", ...frame }}>
      {film === "a" ? (
        <SceneA id={id as ShotIdA} ms={ms} take={take} {...frame} />
      ) : (
        <SceneB id={id as ShotIdB} ms={ms} take={B} {...frame} />
      )}
      {probe && <LayoutProbe {...frame} />}
    </div>
  );
};

/** The same message, cut or repeated to a number of words, with its own end. */
function lengthen({ text }: TakeA, count: number): string {
  const words = text.split(" ");
  const tail = words.slice(-8);
  const body = Array.from(
    { length: count - tail.length },
    (_, i) => words[i % (words.length - tail.length)],
  );
  return [...body, ...tail].join(" ");
}

/** The big line said by the reciter, to decide whether he stays. */
export const ReciterStill: React.FC<{ width: number; height: number }> = (
  frame,
) => (
  <Ground color={CLAY} {...frame}>
    <Reciter x={50} height={frame.height} />
    <BigLine x={780} y={440} size={148} style={{ lineHeight: 1.1 }}>
      No lo escuches.
      <br />
      Léelo.
    </BigLine>
  </Ground>
);

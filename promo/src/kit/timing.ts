export type Shot = { id: string; fromMs: number; toMs: number };
export type Timeline = { shots: Shot[]; totalMs: number };

/** The whole film, its 9:16 cut with sound, or a short silent loop. */
export type Cut = "film" | "tall" | "loop";

const LOOK_MS = 800;
const PER_WORD_MS = 250;

/** How long a line has to stay fully on screen. */
export function readMs(text: string): number {
  const words = text.split(/\s+/).filter(Boolean).length;
  return LOOK_MS + PER_WORD_MS * words;
}

/** Shots one after the other, from their lengths. */
export function inOrder(lengths: Record<string, number>): Timeline {
  let end = 0;
  const shots = Object.entries(lengths).map(([id, ms]) => {
    const fromMs = end;
    end += ms;
    return { id, fromMs, toMs: end };
  });
  return { shots, totalMs: end };
}

export function shot(t: Timeline, id: string): Shot {
  const found = t.shots.find((s) => s.id === id);
  if (!found) throw new Error(`No shot called ${id}`);
  return found;
}

/** When a shot starts. Never, in a cut that leaves it out. */
export function startOf(t: Timeline, id: string): number {
  return t.shots.find((s) => s.id === id)?.fromMs ?? Infinity;
}

/** The shot on screen at a moment. The last one also holds the very end. */
export function shotAt(t: Timeline, ms: number): Shot {
  const last = t.shots[t.shots.length - 1];
  return t.shots.find((s) => ms < s.toMs) ?? last;
}

/** When a frame is shown, to the microsecond: 60ths of a second don't come out
 *  whole, and a shot must not start a hair before its zero. */
export function frameMs(frame: number, fps: number): number {
  return Math.round((frame / fps) * 1e6) / 1e3;
}

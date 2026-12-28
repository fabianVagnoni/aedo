export type Shot = { id: string; fromMs: number; toMs: number };
export type Timeline = { shots: Shot[]; totalMs: number };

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

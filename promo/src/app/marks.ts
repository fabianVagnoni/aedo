// Where the film marks a sentence on Aedo's card, in the card's own px.
export type Box = { x: number; y: number; width: number; height: number };
/** One stretch of underline, and the top of its line of text. */
export type Stroke = { x: number; y: number; width: number; top: number };

/** Between the sentence and what steps back, or that would touch its letters. */
const CLEAR = 1;

/** The last place where the text says this. Null when it doesn't. */
export function sentenceIn(
  text: string,
  sentence: string,
): { from: number; to: number } | null {
  const from = sentence ? text.lastIndexOf(sentence) : -1;
  return from < 0 ? null : { from, to: from + sentence.length };
}

/** All of the text but the sentence: the lines above it, what comes before and
 *  after it on its own lines, and the lines below. */
export function restOf(text: Box, strokes: Stroke[]): Box[] {
  const first = strokes[0];
  const last = strokes[strokes.length - 1];
  const right = text.x + text.width;
  const bottom = text.y + text.height;
  const after = last.x + last.width + CLEAR;
  return [
    { ...text, height: first.top - text.y },
    {
      x: text.x,
      y: first.top,
      width: first.x - CLEAR - text.x,
      height: first.y - first.top,
    },
    {
      x: after,
      y: last.top,
      width: right - after,
      height: last.y - last.top,
    },
    { ...text, y: last.y, height: bottom - last.y },
  ].filter(({ width, height }) => width > 0 && height > 0);
}

/** The first `part` of the strokes, as a pen would leave them. */
export function drawn<S extends { width: number }>(
  strokes: S[],
  part: number,
): S[] {
  let left = part * strokes.reduce((sum, s) => sum + s.width, 0);
  return strokes.flatMap((stroke) => {
    const width = Math.min(stroke.width, left);
    left -= width;
    return width > 0 ? { ...stroke, width } : [];
  });
}

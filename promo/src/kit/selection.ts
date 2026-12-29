export type TextBox = {
  width: number;
  lineHeight: number;
  /** How wide some text is in this box's font. */
  widthOf: (text: string) => number;
};

/** How many characters are selected once a drag from the start of the text
 *  has reached x, y, both from the text's top left corner. */
export function charsTo(
  text: string,
  x: number,
  y: number,
  box: TextBox,
): number {
  const lines = wrap(text, box);
  const at = Math.min(
    lines.length - 1,
    Math.max(0, Math.floor(y / box.lineHeight)),
  );
  const before = lines.slice(0, at).join("").length;
  const line = lines[at].trimEnd();
  let nearest = 0;
  for (let i = 1; i <= line.length; i++) {
    const off = (n: number) => Math.abs(box.widthOf(line.slice(0, n)) - x);
    if (off(i) < off(nearest)) nearest = i;
  }
  return before + nearest;
}

/** The text's lines, each with the space that ends it, as a browser breaks
 *  them. */
function wrap(text: string, { width, widthOf }: TextBox): string[] {
  const lines = [""];
  for (const word of text.match(/\S+\s*/g) ?? []) {
    const line = lines[lines.length - 1];
    if (line && widthOf((line + word).trimEnd()) > width) lines.push(word);
    else lines[lines.length - 1] = line + word;
  }
  return lines;
}

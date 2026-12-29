/** How wide some text is on one line, in px. `font` is a CSS font. */
export function textWidth(text: string, font: string): number {
  const pen = document.createElement("canvas").getContext("2d");
  if (!pen) throw new Error("No canvas to measure text with");
  pen.font = font;
  return pen.measureText(text).width;
}

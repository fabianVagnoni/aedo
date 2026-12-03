/** The most Try read reads: a sentence or two, not a whole note. */
const MAX_CHARS = 200;

/**
 * What Try read reads: what they dictated on Try it, on one line, kept to
 * whole sentences from its end; `fallback` if they dictated nothing.
 */
export const sentenceToRead = (note: string, fallback: string): string => {
  const text = note.replace(/\s+/g, " ").trim();
  if (!text) return fallback;
  if (text.length <= MAX_CHARS) return text;
  const sentences = text.match(/[^.!?。！？]+[.!?。！？]*\s*/g) ?? [text];
  let kept = "";
  for (let i = sentences.length - 1; i >= 0; i--) {
    const next = sentences[i].trim() + (kept ? ` ${kept}` : "");
    if (next.length > MAX_CHARS) break;
    kept = next;
  }
  if (kept) return kept;
  // One long sentence: its start, cut at a word.
  const start = text.slice(0, MAX_CHARS + 1);
  return (
    start.slice(0, start.lastIndexOf(" ")).trim() || text.slice(0, MAX_CHARS)
  );
};

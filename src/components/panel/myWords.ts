/**
 * My words: the rules for the list on the panel's page. They mirror the backend's
 * `normalize_term` (`src-tauri/src/vocabulary/terms.rs`), which silently drops anything
 * that fails them, so the page tells the user instead of saving a word that is never used.
 */

/** Longest word, in code points. */
export const MAX_WORD_CHARS = 40;

/** With more words than this, only the newest are used (the backend's budget). */
export const MAX_USED_WORDS = 65;

const WHITESPACE = /\p{White_Space}+/u;

/** A letter: ASCII, Latin-1 Supplement without × and ÷, and Latin Extended-A. */
const isLetter = (c: string): boolean => {
  const n = c.codePointAt(0) ?? 0;
  return (
    (n >= 0x41 && n <= 0x5a) ||
    (n >= 0x61 && n <= 0x7a) ||
    (n >= 0xc0 && n <= 0xff && n !== 0xd7 && n !== 0xf7) ||
    (n >= 0x100 && n <= 0x17f)
  );
};

const isTermChar = (c: string): boolean =>
  isLetter(c) || (c >= "0" && c <= "9") || " -_.'".includes(c);

/**
 * The word as it would be saved, or null when the backend would drop it: whitespace
 * trimmed and collapsed, 1 to 40 characters, only letters of Western European languages,
 * digits, spaces and - _ . ', and at least one letter.
 */
export function normalizeWord(raw: string): string | null {
  const term = raw.split(WHITESPACE).filter(Boolean).join(" ");
  const chars = [...term];
  if (chars.length === 0 || chars.length > MAX_WORD_CHARS) return null;
  if (!chars.every(isTermChar) || !chars.some(isLetter)) return null;
  return term;
}

/** Whether the backend will use this stored word. Old stores may hold ones it won't. */
export const isUsedWord = (word: string): boolean =>
  normalizeWord(word) !== null;

/**
 * Lowercase with accents removed, for telling duplicates. Rust's `fold` spells out each
 * letter; NFKD, dropping the combining marks, then lowercasing gives the same result for
 * every letter a term can hold (ſ, Ĳ, Ŀ, ŉ and İ included: NFKD splits them as Rust does).
 */
export function fold(s: string): string {
  return s.normalize("NFKD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

export interface AddResult {
  list: string[];
  error?: "invalid" | "duplicate";
}

/** Appends the word at the end, unless it is invalid or already there (any case, any accents). */
export function addWord(list: string[], raw: string): AddResult {
  const word = normalizeWord(raw);
  if (word === null) return { list, error: "invalid" };
  const key = fold(word);
  if (list.some((w) => fold(w) === key)) return { list, error: "duplicate" };
  return { list: [...list, word] };
}

export const removeWord = (list: string[], word: string): string[] =>
  list.filter((w) => w !== word);

/** Newest first: the list is stored oldest first. */
export const displayOrder = (list: string[]): string[] => [...list].reverse();

/**
 * My words: the rules for the list on the panel's page. They mirror the backend's
 * `normalize_term` (`src-tauri/src/vocabulary/terms.rs`), which silently drops anything
 * that fails them, so the page tells the user instead of saving a word that is never used.
 */

/** Longest word, in code points. */
export const MAX_WORD_CHARS = 40;

/** The backend's list holds this many terms; My words take what other sources leave. */
const LIST_PLACES = 100;

/** Places "Use words on screen" keeps for screen and recently seen words, before My words. */
const SCREEN_PLACES = 35;

/**
 * Whether only the newest of `count` words are used: past 65 with "Use words on screen" on,
 * past 100 with it off.
 */
export const overflows = (count: number, screenWords: boolean): boolean =>
  count > LIST_PLACES - (screenWords ? SCREEN_PLACES : 0);

const WHITESPACE = /\p{White_Space}+/u;

/** Letters Parakeet cannot write: the backend's `UNWRITABLE` in `terms.rs`. */
const UNWRITABLE = new Set([
  0xcb, 0xcf, 0xd0, 0xd1, 0xd2, 0xd9, 0xdb, 0xde, 0xf0, 0xfe, 0xff, 0x108,
  0x109, 0x110, 0x114, 0x115, 0x11c, 0x11d, 0x11e, 0x11f, 0x124, 0x125, 0x128,
  0x129, 0x12c, 0x12d, 0x130, 0x131, 0x132, 0x133, 0x134, 0x135, 0x138, 0x139,
  0x13f, 0x140, 0x149, 0x14a, 0x14b, 0x14c, 0x14d, 0x14e, 0x14f, 0x154, 0x156,
  0x157, 0x15c, 0x15d, 0x15e, 0x15f, 0x162, 0x163, 0x166, 0x167, 0x168, 0x169,
  0x16c, 0x16d, 0x174, 0x175, 0x176, 0x177, 0x178, 0x17f,
]);

/**
 * A letter: ASCII, Latin-1 Supplement without × and ÷, and Latin Extended-A, less the
 * letters Parakeet cannot write.
 */
const isLetter = (c: string): boolean => {
  const n = c.codePointAt(0) ?? 0;
  return (
    (n >= 0x41 && n <= 0x5a) ||
    (n >= 0x61 && n <= 0x7a) ||
    (((n >= 0xc0 && n <= 0xff && n !== 0xd7 && n !== 0xf7) ||
      (n >= 0x100 && n <= 0x17f)) &&
      !UNWRITABLE.has(n))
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
 * every letter a term can hold.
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

/**
 * Learned words to list under My words: the ones My words don't already hold (any case,
 * any accents), in the backend's order, most recently used first.
 */
export function learnedToShow(words: string[], learned: string[]): string[] {
  const mine = new Set(words.map(fold));
  return learned.filter((w) => !mine.has(fold(w)));
}

/**
 * Which row's remove button gets focus after the row `removed` goes, from the rows in
 * display order (keys): the next one, else the previous one, else null for the add field.
 */
export function focusAfterRemoval(
  rows: string[],
  removed: string,
): string | null {
  const at = rows.indexOf(removed);
  if (at < 0) return null;
  return rows[at + 1] ?? rows[at - 1] ?? null;
}

import assert from "node:assert/strict";
import {
  addWord,
  displayOrder,
  focusAfterRemoval,
  fold,
  isUsedWord,
  learnedToShow,
  normalizeWord,
  overflows,
  removeWord,
} from "./myWords";

// The brief's cases.
assert.deepEqual(addWord([], " Zyphrex ").list, ["Zyphrex"]);
assert.equal(addWord([], " Zyphrex ").error, undefined);
assert.equal(addWord(["Núñez"], "nunez").error, "duplicate");
assert.deepEqual(addWord(["Núñez"], "nunez").list, ["Núñez"]);
assert.deepEqual(addWord([], "O'Neill").list, ["O'Neill"]);
assert.equal(addWord([], "名前").error, "invalid");
assert.deepEqual(addWord(["a"], "名前").list, ["a"]);
assert.deepEqual(displayOrder(["a", "b"]), ["b", "a"]);

// Appends at the end, and displayOrder does not mutate.
const list = ["a", "b"];
assert.deepEqual(addWord(list, "c").list, ["a", "b", "c"]);
displayOrder(list);
assert.deepEqual(list, ["a", "b"]);

// Duplicates ignore case and accents both ways.
assert.equal(addWord(["Zyphrex"], "ZYPHREX").error, "duplicate");
assert.equal(addWord(["nunez"], "NÚñEZ").error, "duplicate");
assert.equal(addWord(["Ångström"], "angstrom").error, "duplicate");
assert.equal(addWord(["Łódź"], "łodz").error, "duplicate");
assert.equal(addWord(["Zyphrex"], "Zyphrex  2").error, undefined);

// Whitespace is trimmed and collapsed, like normalize_term.
assert.equal(normalizeWord("  RTX \t 5070 \n"), "RTX 5070");
assert.equal(normalizeWord(" Zyphrex "), "Zyphrex");
assert.equal(normalizeWord(""), null);
assert.equal(normalizeWord("   "), null);

// Allowed characters: ASCII letters and digits, Latin-1 and Latin Extended-A letters,
// space and - _ . '.
assert.equal(normalizeWord("O'Neill"), "O'Neill");
assert.equal(normalizeWord("snake_case.v2-x"), "snake_case.v2-x");
assert.equal(normalizeWord("Åsa ñandú Çelik Łódź"), "Åsa ñandú Çelik Łódź");
assert.equal(normalizeWord("þ"), null); // U+00FE: Parakeet cannot write it
assert.equal(normalizeWord("ý"), "ý"); // U+00FD, the last Latin-1 letter it can write
assert.equal(normalizeWord("Ā"), "Ā"); // U+0100
assert.equal(normalizeWord("ž"), "ž"); // U+017E
// Letters Parakeet cannot write, as the backend's UNWRITABLE.
assert.equal(normalizeWord("ESPAÑA"), null); // U+00D1, though ñ is fine
assert.equal(normalizeWord("Çağrı"), null); // U+011F, U+0131
assert.equal(normalizeWord("ſ"), null); // U+017F
// Not allowed: the signs between the Latin-1 letters, the curly apostrophe, symbols,
// anything beyond Latin Extended-A, CJK.
assert.equal(normalizeWord("a×b"), null); // U+00D7
assert.equal(normalizeWord("a÷b"), null); // U+00F7
assert.equal(normalizeWord("AT&T"), null);
assert.equal(normalizeWord("O’Neill"), null);
assert.equal(normalizeWord("Ɓ"), null); // U+0181, Latin Extended-B
assert.equal(normalizeWord("Привет"), null);
assert.equal(normalizeWord("名前"), null);
assert.equal(normalizeWord("a¡b"), null); // U+00A1, below the letters
assert.equal(normalizeWord("a¿b"), null); // U+00BF
assert.equal(normalizeWord("a,b"), null);

// At least one letter.
assert.equal(normalizeWord("123"), null);
assert.equal(normalizeWord("- _ . '"), null);
assert.equal(normalizeWord("5070 x"), "5070 x");

// 1 to 40 characters, counted as code points, after collapsing.
assert.equal(normalizeWord("a".repeat(40)), "a".repeat(40));
assert.equal(normalizeWord("a".repeat(41)), null);
assert.equal(normalizeWord("ñ".repeat(40)), "ñ".repeat(40));
assert.equal(normalizeWord("ñ".repeat(41)), null);
assert.equal(normalizeWord(`  ${"a ".repeat(20)} `), "a ".repeat(19) + "a"); // 39 once collapsed
assert.equal(
  normalizeWord(`${"a".repeat(20)}      ${"b".repeat(19)}`)?.length,
  40,
);
// A decomposed accent is a combining mark, which is not allowed: it counts as invalid.
assert.equal(normalizeWord("Núñez"), null);

// Removing keeps the order and only the exact word goes.
assert.deepEqual(removeWord(["a", "b", "c"], "b"), ["a", "c"]);
assert.deepEqual(removeWord(["a", "A"], "a"), ["A"]);
assert.deepEqual(removeWord(["a"], "z"), ["a"]);

// Stored words the backend would drop are not "used".
assert.equal(isUsedWord("Zyphrex"), true);
assert.equal(isUsedWord("AT&T"), false);
assert.equal(isUsedWord("名前"), false);
assert.equal(isUsedWord(""), false);

// fold, for the letters whose NFKD form is not just base + mark (it matches the Rust fold).
assert.equal(fold("ß"), "ß");
assert.equal(fold("ſ"), "s");
assert.equal(fold("Ĳ"), "ij");
assert.equal(fold("Ŀ"), "l·");
assert.equal(fold("İ"), "i");
assert.equal(fold("Ÿ"), "y");
assert.equal(fold("Ø"), "ø");
assert.equal(fold("Æ"), "æ");

// Learned words: shown in the backend's order, less those My words already hold.
assert.deepEqual(learnedToShow(["Qwen"], ["Okonkwo", "Zyphrex"]), [
  "Okonkwo",
  "Zyphrex",
]);
assert.deepEqual(
  learnedToShow(["zyphrex", "Núñez"], ["Zyphrex", "nunez", "Okonkwo"]),
  ["Okonkwo"],
);
assert.deepEqual(learnedToShow([], []), []);

// The note that only the newest words are used: past 65 with "Use words on screen" on
// (screen and recent words take 35 of the 100 places first), past 100 with it off.
assert.equal(overflows(65, true), false);
assert.equal(overflows(66, true), true);
assert.equal(overflows(70, false), false);
assert.equal(overflows(100, false), false);
assert.equal(overflows(101, false), true);
assert.equal(overflows(0, true), false);

// After a removal, focus goes to the next row's remove button, else the previous one's,
// else (null) the add field.
const rows = ["mine:c", "mine:b", "mine:a", "learned:Okonkwo"];
assert.equal(focusAfterRemoval(rows, "mine:b"), "mine:a");
assert.equal(focusAfterRemoval(rows, "mine:c"), "mine:b");
assert.equal(focusAfterRemoval(rows, "mine:a"), "learned:Okonkwo");
assert.equal(focusAfterRemoval(rows, "learned:Okonkwo"), "mine:a");
assert.equal(focusAfterRemoval(["mine:a"], "mine:a"), null);
assert.equal(focusAfterRemoval([], "mine:a"), null);
assert.equal(focusAfterRemoval(rows, "mine:z"), null);

console.log("myWords tests passed");

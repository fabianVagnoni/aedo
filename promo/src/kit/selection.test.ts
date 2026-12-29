import { expect, test } from "bun:test";
import { charsTo } from "./selection";

// Every letter 10 px wide: lines of ten letters.
const box = {
  width: 100,
  lineHeight: 20,
  widthOf: (t: string) => t.length * 10,
};
const text = "one two three four"; // "one two" / "three four"

test("a drag along the first line selects up to the pointer", () => {
  expect(charsTo(text, 0, 10, box)).toBe(0);
  expect(charsTo(text, 41, 10, box)).toBe(4);
  expect(charsTo(text, 500, 10, box)).toBe(7);
});

test("on the second line, all of the first is selected too", () => {
  expect(charsTo(text, 0, 30, box)).toBe("one two ".length);
  expect(charsTo(text, 49, 30, box)).toBe("one two three".length);
  expect(charsTo(text, 500, 30, box)).toBe(text.length);
  expect(charsTo(text, 500, 90, box)).toBe(text.length);
});

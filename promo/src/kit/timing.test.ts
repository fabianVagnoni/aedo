import { expect, test } from "bun:test";
import { frameMs, inOrder, readMs, shotAt } from "./timing";

test("0.8 seconds, and a quarter of a second per word", () => {
  expect(readMs("No lo escuches. Léelo.")).toBe(1800);
  expect(readMs("  Free.  No account. ")).toBe(1550);
});

test("each moment belongs to one shot", () => {
  const t = inOrder({ one: 1000, two: 500 });
  expect(shotAt(t, 0).id).toBe("one");
  expect(shotAt(t, 999.9).id).toBe("one");
  expect(shotAt(t, 1000).id).toBe("two");
  expect(shotAt(t, 1500).id).toBe("two");
});

test("a frame on a whole millisecond is exactly on it", () => {
  // Three frames are 50 ms. A hair less, and what starts there would be late.
  for (let i = 0; i < 1000; i++) expect(frameMs(3 * i, 60)).toBe(50 * i);
});

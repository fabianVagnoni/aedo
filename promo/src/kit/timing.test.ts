import { expect, test } from "bun:test";
import { readMs } from "./timing";

test("0.8 seconds, and a quarter of a second per word", () => {
  expect(readMs("No lo escuches. Léelo.")).toBe(1800);
  expect(readMs("  Free.  No account. ")).toBe(1550);
});

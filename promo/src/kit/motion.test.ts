import { expect, test } from "bun:test";
import { between, slideIn } from "./motion";

test("between runs from 0 to 1 and stays there", () => {
  expect(between(90, 100, 200)).toBe(0);
  expect(between(150, 100, 200)).toBe(0.5);
  expect(between(900, 100, 200)).toBe(1);
});

test("something slides in, stays exactly in place, and slides out", () => {
  const move = { fromMs: 1000, inMs: 1300, outMs: 3000 };
  expect(slideIn(999, move)).toBe(0);
  expect(slideIn(1150, move)).toBeGreaterThan(0.5);
  for (const ms of [1300, 2000, 3000]) expect(slideIn(ms, move)).toBe(1);
  expect(slideIn(3100, move)).toBeLessThan(1);
  expect(slideIn(3000 + 300, move)).toBe(0);
});

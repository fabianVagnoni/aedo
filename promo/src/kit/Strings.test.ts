import { expect, test } from "bun:test";
import { swing } from "./Strings";

test("a plucked string dies away", () => {
  expect(swing(0)).toEqual({ reach: 1, now: 1 });
  expect(swing(600).reach).toBeCloseTo(0.25);
  expect(swing(1300)).toEqual({ reach: 0, now: 0 });
});

test("a humming string keeps moving to both sides", () => {
  const places = Array.from(
    { length: 12 },
    (_, i) => swing(5000 + i * (1000 / 60), 0.25).now,
  );
  expect(Math.max(...places)).toBeGreaterThan(0.2);
  expect(Math.min(...places)).toBeLessThan(-0.2);
});

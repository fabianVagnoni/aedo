import { expect, test } from "bun:test";
import { readWav } from "./wav.mjs";

const NOTES = { A3: 220, D4: 293.66, A4: 440, D5: 587.33, E5: 659.26 };
const sfx = (name) =>
  readWav(new URL(`../public/sfx/${name}.wav`, import.meta.url));

/** How strong one frequency is, from `fromS` on, over `seconds`. */
function strength({ mono, rate }, hz, fromS, seconds) {
  const start = Math.round(fromS * rate);
  const length = Math.round(seconds * rate);
  let re = 0;
  let im = 0;
  for (let i = 0; i < length; i++) {
    const window = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / length);
    const v = (mono[start + i] ?? 0) * window;
    re += v * Math.cos((2 * Math.PI * hz * i) / rate);
    im += v * Math.sin((2 * Math.PI * hz * i) / rate);
  }
  return Math.hypot(re, im) / length;
}

/** How far from `hz` the sound really is, in cents. */
function centsOff(sound, hz, fromS, seconds = 0.8) {
  let best = { cents: 0, level: -1 };
  for (let cents = -40; cents <= 40; cents++) {
    const level = strength(sound, hz * 2 ** (cents / 1200), fromS, seconds);
    if (level > best.level) best = { cents, level };
  }
  return best.cents;
}

const level = ({ mono, rate }, fromS, seconds) => {
  const part = mono.subarray(fromS * rate, (fromS + seconds) * rate);
  return Math.sqrt(part.reduce((sum, v) => sum + v * v, 0) / part.length);
};
const db = (ratio) => 20 * Math.log10(ratio);

for (const [name, note] of [
  ["pluck-1", "A4"],
  ["pluck-2", "D5"],
  ["pluck-3", "E5"],
  ["low-1", "A3"],
  ["low-2", "D4"],
]) {
  test(`${name} is an ${note} that rings and dies away`, () => {
    const sound = sfx(name);
    const hz = NOTES[note];
    expect(Math.abs(centsOff(sound, hz, 0.1))).toBeLessThanOrEqual(5);
    const fundamental = strength(sound, hz, 0.1, 0.5);
    for (const partial of [2, 3, 4, 5]) {
      const over = db(fundamental / strength(sound, hz * partial, 0.1, 0.5));
      expect(over).toBeGreaterThan(10);
    }
    const lost = db(level(sound, 1, 0.2) / level(sound, 0.05, 0.2));
    expect(lost).toBeLessThan(-12);
    expect(lost).toBeGreaterThan(-45);
  });
}

test("the signature is A, E, E in lengths 1, 2, 3", () => {
  const sound = sfx("signature");
  expect(Math.abs(centsOff(sound, NOTES.A4, 0.02))).toBeLessThanOrEqual(8);
  expect(Math.abs(centsOff(sound, NOTES.E5, 0.9))).toBeLessThanOrEqual(5);
  const rises = [0.28, 0.84].map((at) =>
    db(level(sound, at + 0.015, 0.03) / level(sound, at - 0.04, 0.03)),
  );
  for (const rise of rises) expect(rise).toBeGreaterThan(2);
});

for (const [name, notes] of [
  ["hold", ["A3"]],
  ["hum", ["A3", "D4"]],
]) {
  test(`${name} holds ${notes.join(" and ")}`, () => {
    for (const note of notes) {
      expect(
        Math.abs(centsOff(sfx(name), NOTES[note], 0, 8)),
      ).toBeLessThanOrEqual(5);
    }
  });
}

test("held sounds repeat without a click", () => {
  for (const name of ["hold", "hum", "room"]) {
    const { mono } = sfx(name);
    let step = 0;
    for (let i = 1; i < mono.length; i++) {
      step = Math.max(step, Math.abs(mono[i] - mono[i - 1]));
    }
    expect(Math.abs(mono[0] - mono[mono.length - 1])).toBeLessThanOrEqual(step);
  }
});

test("every hit starts at once and ends in silence", () => {
  for (const name of [
    "pluck-1",
    "pluck-2",
    "pluck-3",
    "signature",
    "key-down",
    "key-up",
    "type-1",
    "type-2",
    "type-3",
    "tick",
    "drop",
  ]) {
    const { mono, rate } = sfx(name);
    const peak = mono.reduce((m, v) => Math.max(m, Math.abs(v)), 0);
    expect(peak).toBeLessThan(0.9);
    const heard = mono.findIndex((v) => Math.abs(v) > peak / 10);
    expect(heard / rate).toBeLessThan(0.012);
    expect(Math.abs(mono[mono.length - 1])).toBeLessThan(0.002);
  }
});

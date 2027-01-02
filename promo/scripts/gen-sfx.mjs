// Makes every sound in the films from code, into public/sfx/. Same files every
// time. Run it again after changing a recipe: node scripts/gen-sfx.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import { wavOf } from "./wav.mjs";

const SR = 48000; // The rate Remotion mixes at.
const OUT = new URL("../public/sfx/", import.meta.url);
const NOTE = { A3: 220, D4: 293.66, A4: 440, D5: 587.33, E5: 659.26 };
/** An eighth note of the signature, which borrows the rhythm of the oldest
 *  complete song we have, the Seikilos epitaph. */
const EIGHTH_S = 0.28;

// ---- parts ----

function random(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const seconds = (s) => new Float64Array(Math.round(s * SR));

function noise(seed, length) {
  const next = random(seed);
  return Float64Array.from({ length }, () => next() * 2 - 1);
}

/** Attack, then a fall to 1/e every `d` seconds. */
const hit = (attack, d) => (t) =>
  t < attack ? t / attack : Math.exp(-(t - attack) / d);

function add(out, x, gain = 1, atS = 0, envelope = () => 1) {
  const from = Math.round(atS * SR);
  for (let i = 0; i < x.length && from + i < out.length; i++) {
    out[from + i] += x[i] * gain * envelope(i / SR);
  }
  return out;
}

const sine = (length, hz) => {
  let phase = 0;
  return Float64Array.from({ length }, (_, i) => {
    phase += (2 * Math.PI * (typeof hz === "function" ? hz(i / SR) : hz)) / SR;
    return Math.sin(phase);
  });
};

/** Chamberlin's filter: what is below, around or above `hz`. */
function filter(x, hz, kind = "low", q = 0.7) {
  const f = 2 * Math.sin((Math.PI * hz) / SR);
  let low = 0;
  let band = 0;
  return x.map((v) => {
    low += f * band;
    const high = v - low - band / q;
    band += f * high;
    return kind === "low" ? low : kind === "band" ? band : high;
  });
}

/** One gut string, plucked with a finger over a small wooden box. */
function pluck(hz, { length = 3, t60 = 2.2, seed = 1, vel = 0.8 } = {}) {
  const bright = 0.125;
  const where = 0.35; // Along the string. Lower is thinner.
  const n = Math.round(length * SR);
  const out = new Float64Array(n);
  const next = random(seed);
  // Every string swings two ways at once, a hair apart in pitch.
  for (const [cents, gain] of [
    [-1.2, 0.6],
    [1.4, 0.4],
  ]) {
    const f = hz * 2 ** (cents / 1200);
    const period = SR / f;
    const w = (2 * Math.PI * f) / SR;
    const delay =
      period -
      Math.atan2(bright * Math.sin(w), 1 - bright + bright * Math.cos(w)) / w;
    const whole = Math.floor(delay - 0.5);
    const tune = (1 - (delay - whole)) / (1 + (delay - whole));
    const keep = 10 ** (-3 / (f * t60));

    // The finger: soft noise, one period long.
    let push = Float64Array.from({ length: Math.floor(period) }, () => {
      return next() * 2 - 1;
    });
    const soft = 1 - Math.exp((-2 * Math.PI * hz * (1 + 1.5 * vel)) / SR);
    for (let pass = 0; pass < 2; pass++) {
      let s = push[push.length - 1];
      push = push.map((v) => (s += soft * (v - s)));
    }
    const gap = Math.max(1, Math.floor(where * period));
    push = push.map((v, i) => v - (i >= gap ? push[i - gap] : 0));
    const middle = push.reduce((a, b) => a + b, 0) / push.length;
    push = push.map((v) => v - middle);

    const line = new Float64Array(whole);
    let [last, inBefore, outBefore, j] = [0, 0, 0, 0];
    for (let i = 0; i < n; i++) {
      const d = line[j];
      const s = keep * ((1 - bright) * d + bright * last);
      last = d;
      const o = tune * s + inBefore - tune * outBefore;
      inBefore = s;
      outBefore = o;
      const y = (push[i] ?? 0) + o;
      line[j] = y;
      out[i] += gain * y;
      j = (j + 1) % whole;
    }
  }
  return scaled(boxed(out), vel);
}

/** The hollow of a small soundbox: three quick resonances. */
function boxed(x) {
  const out = Float64Array.from(x);
  for (const [hz, fall, gain] of [
    [210, 45, 0.012],
    [430, 70, 0.009],
    [880, 110, 0.005],
  ]) {
    const r = Math.exp(-fall / SR);
    const w = (2 * Math.PI * hz) / SR;
    let [y1, y2] = [0, 0];
    for (let i = 0; i < x.length; i++) {
      const y = r * Math.sin(w) * x[i] + 2 * r * Math.cos(w) * y1 - r * r * y2;
      y2 = y1;
      y1 = y;
      out[i] += gain * y;
    }
  }
  return out;
}

/** A pluck with the other strings answering quietly, as they do on one frame. */
function onLyre(hz, options) {
  const x = pluck(hz, options);
  Object.values(NOTE)
    .filter((other) => other >= NOTE.A4 && other !== hz)
    .forEach((other, i) => {
      add(
        x,
        pluck(other, { ...options, seed: options.seed + 20 + i }),
        0.045,
        0.012,
        (t) => Math.min(1, t / 0.08),
      );
    });
  return x;
}

/** A string kept sounding, as long as wanted, that can repeat without a seam. */
function held(notes, seed) {
  const next = random(seed);
  const loopS = 8;
  const out = seconds(loopS);
  for (const note of notes) {
    for (let k = 1; k <= 7; k++) {
      for (const cents of [-1.5, 1.5]) {
        // Whole turns per loop, so the end meets the start.
        const turns = Math.round(note * k * 2 ** (cents / 1200) * loopS);
        const swells = 1 + Math.floor(next() * 4);
        const phase = next() * 2 * Math.PI;
        const swellPhase = next() * 2 * Math.PI;
        const gain = 1 / k ** 1.9;
        for (let i = 0; i < out.length; i++) {
          const turn = (2 * Math.PI * i) / out.length;
          out[i] +=
            gain *
            (0.75 + 0.25 * Math.sin(swells * turn + swellPhase)) *
            Math.sin(turns * turn + phase);
        }
      }
    }
  }
  return out;
}

const scaled = (x, peak) => {
  const top = x.reduce((m, v) => Math.max(m, Math.abs(v)), 0) || 1;
  return x.map((v) => (v * peak) / top);
};

/** Ends a hit without a click. */
function closed(x) {
  const start = Math.round(0.001 * SR);
  const end = Math.round(0.03 * SR);
  for (let i = 0; i < start; i++) x[i] *= i / start;
  for (let i = 0; i < end; i++) x[x.length - 1 - i] *= i / end;
  return x;
}

/** A key: the finger's tap, then the plate under it. */
function key({ seed, tap, plate, fall, length = 0.12 }) {
  const x = seconds(length);
  add(
    x,
    filter(noise(seed, x.length), tap, "band", 1.4),
    1,
    0,
    hit(0.0004, fall),
  );
  add(x, sine(x.length, plate), 0.5, 0.002, hit(0.001, fall * 1.8));
  return x;
}

// ---- the sounds ----

// Each seed is a string whose own note is clearly its loudest: about 15 dB over
// the next partial, so the five sound like one instrument.
const HITS = {
  "pluck-1": () => onLyre(NOTE.A4, { seed: 3 }),
  "pluck-2": () => onLyre(NOTE.D5, { seed: 20 }),
  "pluck-3": () => onLyre(NOTE.E5, { seed: 18 }),
  // The two low strings of the talk keys.
  "low-1": () => onLyre(NOTE.A3, { seed: 24, t60: 2.6 }),
  "low-2": () => onLyre(NOTE.D4, { seed: 8, t60: 2.6 }),
  // Struck a few ms off the beat, each a little firmer than the last.
  signature: () => {
    const x = seconds(5);
    const notes = [
      [NOTE.A4, 0, 0.7, 10],
      [NOTE.E5, EIGHTH_S + 0.007, 0.78, 29],
      [NOTE.E5, 3 * EIGHTH_S - 0.009, 0.95, 18],
    ];
    for (const [hz, at, vel, seed] of notes) {
      add(x, onLyre(hz, { seed, vel, length: 5 - at, t60: 3 }), vel, at);
    }
    return x;
  },
  "key-down": () => key({ seed: 11, tap: 1900, plate: 170, fall: 0.009 }),
  "key-up": () => key({ seed: 12, tap: 3100, plate: 260, fall: 0.005 }),
  "type-1": () => key({ seed: 13, tap: 2500, plate: 230, fall: 0.006 }),
  "type-2": () => key({ seed: 14, tap: 2200, plate: 205, fall: 0.0065 }),
  "type-3": () => key({ seed: 15, tap: 2800, plate: 245, fall: 0.0055 }),
  // The scroll wheel.
  tick: () =>
    key({ seed: 16, tap: 3600, plate: 900, fall: 0.003, length: 0.06 }),
  // A dry wooden click, for a word that falls.
  drop: () => {
    const x = seconds(0.14);
    add(
      x,
      sine(x.length, (t) => 620 + 420 * Math.exp(-t / 0.006)),
      1,
      0,
      hit(0.0006, 0.014),
    );
    add(
      x,
      filter(noise(17, x.length), 2600, "band"),
      0.35,
      0,
      hit(0.0004, 0.003),
    );
    return x;
  },
};

const LOOPS = {
  hold: () => held([NOTE.A3], 31),
  hum: () => held([NOTE.A3, NOTE.D4], 32),
  // A quiet room: low air, and a breath of hiss.
  room: () => {
    const [length, seam] = [6 * SR, SR];
    const raw = noise(33, length + seam);
    const air = filter(filter(raw, 180), 320);
    const hiss = filter(filter(noise(34, length + seam), 5000), 1500, "high");
    const x = air.map((v, i) => v + 0.02 * hiss[i]);
    // The end fades into the start, so it repeats without a seam.
    return x.slice(0, length).map((v, i) => {
      if (i >= seam) return v;
      const part = (i / seam) * (Math.PI / 2);
      return v * Math.sin(part) + x[length + i] * Math.cos(part);
    });
  },
};

mkdirSync(OUT, { recursive: true });
const PEAK = 0.85;
for (const [name, make] of Object.entries(HITS)) {
  const x = closed(scaled(make(), PEAK));
  writeFileSync(new URL(`${name}.wav`, OUT), wavOf(x, SR));
}
for (const [name, make] of Object.entries(LOOPS)) {
  writeFileSync(new URL(`${name}.wav`, OUT), wavOf(scaled(make(), PEAK), SR));
}

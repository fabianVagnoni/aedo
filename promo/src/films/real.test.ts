import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { zoom, type View } from "../kit/Clip";
import { readMs, shot, startOf } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { checkFootage, DICTATION, HEADING, WHATSAPP } from "../takes/footage";
import { beatsA } from "./a/beats";
import { TALL_A, WIDE_A } from "./a/layout";
import { cuesA } from "./a/sound";
import { REAL_A, SMALL_PRINT_A, timelineA } from "./a/timeline";
import { beatsB } from "./b/beats";
import { WIDE_B } from "./b/layout";
import { cuesB } from "./b/sound";
import {
  NAMES_B,
  REAL_B,
  REAL_LABEL_B,
  SMALL_PRINT_B,
  timelineB,
} from "./b/timeline";

const fits = (
  clip: { width: number; height: number },
  { x, y, scale }: View,
  seen: { width: number; height: number },
) => {
  expect(x).toBeGreaterThanOrEqual(0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(x + seen.width / scale).toBeLessThanOrEqual(clip.width + 1);
  expect(y + seen.height / scale).toBeLessThanOrEqual(clip.height + 1);
};

const secondsOf = (from: number, to: number, fps: number) => (to - from) / fps;

test("the recordings are in order, and there", () => {
  expect(
    checkFootage(WHATSAPP, [WHATSAPP.keys, WHATSAPP.card, WHATSAPP.text]),
  ).toEqual([]);
  expect(
    checkFootage(DICTATION, [
      DICTATION.voiceFrame,
      DICTATION.release,
      DICTATION.text,
    ]),
  ).toEqual([]);
  for (const file of [WHATSAPP.file, DICTATION.file, DICTATION.voice]) {
    expect(existsSync(`public/${file}`)).toBe(true);
  }
});

test("a moment outside the recording, or before the last, is a problem", () => {
  expect(checkFootage(WHATSAPP, [20, 10])).toContain(
    "its moments go back in time",
  );
  expect(checkFootage(WHATSAPP, [20, WHATSAPP.frames])).toContain(
    "a moment is after its last frame",
  );
});

test("the only figures film A gives are the recording's own", () => {
  const [heard] = REAL_A.heard.match(/\d+/)!;
  const [written] = REAL_A.written.match(/\d+/)!;
  expect(Number(heard)).toBe(Math.round(WHATSAPP.lengthSecs));
  const took = secondsOf(WHATSAPP.keys, WHATSAPP.text, WHATSAPP.fps);
  // Never rounded in our favour.
  expect(Number(written)).toBe(Math.ceil(took));
});

test("the real shots play at their own speed", () => {
  for (const cut of ["film", "tall"] as const) {
    const a = beatsA(A, cut);
    expect(a.realText - a.realKeys[2]).toBeCloseTo(
      1000 * secondsOf(WHATSAPP.keys, WHATSAPP.text, WHATSAPP.fps),
      0,
    );
  }
  const b = beatsB(B);
  expect(b.realText - b.realRelease).toBeCloseTo(
    1000 * secondsOf(DICTATION.release, DICTATION.text, DICTATION.fps),
    0,
  );
  expect(b.realRelease - b.realVoice).toBeCloseTo(
    1000 * secondsOf(DICTATION.voiceFrame, DICTATION.release, DICTATION.fps),
    0,
  );
});

test("A: the real chat comes after the drawn one, and before the singer", () => {
  expect(timelineA(A).shots.map((s) => s.id)).toEqual([
    "arrive",
    "press",
    "wait",
    "land",
    "end",
    "reply",
    "real",
    "line",
    "safe",
    "card",
  ]);
  expect(timelineA(A, "tall").shots.map((s) => s.id)).toEqual([
    "arrive",
    "press",
    "wait",
    "land",
    "end",
    "real",
    "line",
    "safe",
    "card",
  ]);
  expect(startOf(timelineA(A, "loop"), "real")).toBe(Infinity);
});

test("B: the real box comes before the line it proves, only in the film", () => {
  const ids = timelineB(B).shots.map((s) => s.id);
  expect(ids.slice(ids.indexOf("written"), ids.indexOf("card"))).toEqual([
    "written",
    "real",
    "lineWrite",
    "names",
    "local",
  ]);
  for (const cut of ["tall", "loop"] as const) {
    expect(startOf(timelineB(B, cut), "real")).toBe(Infinity);
  }
});

test("A: once the text lands, there is time for the figure and the sentence", () => {
  for (const cut of ["film", "tall"] as const) {
    const real = shot(timelineA(A, cut), "real");
    expect(real.toMs - beatsA(A, cut).realText).toBeGreaterThanOrEqual(
      readMs(`${REAL_A.written} ${WHATSAPP.says}`),
    );
  }
});

test("A: no string crosses the words, and the camera is still when they land", () => {
  for (const cut of ["film", "tall"] as const) {
    const a = beatsA(A, cut);
    const real = shot(timelineA(A, cut), "real");
    expect(a.realKeys[0]).toBeGreaterThan(real.fromMs);
    expect(a.realHeard).toBeGreaterThanOrEqual(a.realStringsGone);
    expect(a.realHeard).toBeLessThan(a.realText);
    // The card is seen where it opens, beside the message.
    expect(a.realCameraFrom).toBeGreaterThan(a.realCard + 200);
    expect(a.realCameraTo).toBeLessThan(a.realText - 300);
    expect(a.realUnderlineFrom).toBeGreaterThan(a.realText);
    expect(real.toMs - a.realUnderlineTo).toBeGreaterThanOrEqual(2000);
  }
});

test("A: the message is not heard here either, only the keys are", () => {
  const a = beatsA(A);
  const cues = cuesA(A);
  for (const atMs of a.realKeys) {
    expect(
      cues.filter((c) => c.atMs === atMs && c.file.includes("pluck")),
    ).toHaveLength(1);
  }
  expect(cues.every((c) => c.file.startsWith("sfx/"))).toBe(true);
});

test("B: the voice is heard where it is seen, and the keys come up after it", () => {
  const b = beatsB(B);
  const real = shot(timelineB(B), "real");
  const voice = cuesB(B).find((c) => c.file === DICTATION.voice)!;
  expect(voice.atMs).toBe(b.realVoice);
  expect(b.realVoice).toBeGreaterThanOrEqual(real.fromMs);
  expect(DICTATION.voiceEndMs).toBeLessThan(b.realRelease - b.realVoice);
  expect(DICTATION.words.at(-1)!.atMs).toBeLessThan(DICTATION.voiceEndMs);
  expect(DICTATION.words.map((w) => w.text).join(" ")).toBe(DICTATION.says);
  expect(real.toMs - b.realText).toBeGreaterThanOrEqual(1000);
  expect(real.toMs - real.fromMs).toBeGreaterThanOrEqual(readMs(REAL_B));
});

test("the voice in the real shot isn't in a cut without it", () => {
  expect(cuesB(B, "tall").some((c) => c.file === DICTATION.voice)).toBe(false);
});

test("the camera starts on one view, ends on another, and keeps one point still", () => {
  const from = { x: 5, y: 0, scale: 0.76 };
  const to = { x: 1048, y: 618, scale: 1.93 };
  for (const key of ["x", "y", "scale"] as const) {
    expect(zoom(from, to, 0)[key]).toBeCloseTo(from[key], 6);
    expect(zoom(from, to, 1)[key]).toBeCloseTo(to[key], 6);
  }
  const still =
    (to.x * to.scale - from.x * from.scale) / (to.scale - from.scale);
  const onScreen = (c: typeof from) => (still - c.x) * c.scale;
  expect(onScreen(zoom(from, to, 0.5))).toBeCloseTo(onScreen(from), 6);
  // As fast at the start as at the end, to the eye.
  expect(zoom(from, to, 0.5).scale).toBeCloseTo(
    Math.sqrt(from.scale * to.scale),
    6,
  );
});

test("the words on screen are the ones checked above", () => {
  for (const { real } of [WIDE_A, TALL_A]) {
    expect(real.heard.lines.join(" ")).toBe(REAL_A.heard);
    expect(real.written.lines.join(" ")).toBe(REAL_A.written);
    expect(real.label.lines.join(" ")).toBe(REAL_A.label);
  }
});

test("no camera shows more than the recording has", () => {
  for (const [{ real }, width, height] of [
    [WIDE_A, 1920, 1080],
    [TALL_A, 1080, 1920],
  ] as const) {
    const { left, top } = real.window;
    const seen = {
      width: Math.min(width - left, real.window.width),
      height: Math.min(height - top, real.window.height),
    };
    fits(WHATSAPP, real.from, seen);
    fits(WHATSAPP, real.to, seen);
  }
  const { window, view } = WIDE_B.real!;
  fits(DICTATION, view, window);
});

test("the row that never finishes saving is out of the picture", () => {
  // Aedo's card has a second, stuck row under a line, a fault of 0.2.4.
  for (const [{ real }, height] of [
    [WIDE_A, 1080],
    [TALL_A, 1920],
  ] as const) {
    const bottom = Math.min(height - real.window.top, real.window.height);
    const seenTo = real.to.y + bottom / real.to.scale;
    expect(seenTo).toBeLessThanOrEqual(WHATSAPP.marks.divider);
    expect(seenTo).toBeGreaterThan(WHATSAPP.marks.textBottom);
  }
});

test("B: the text is underlined once it is there, while the box is still shown", () => {
  const b = beatsB(B);
  const real = shot(timelineB(B), "real");
  expect(b.realUnderlineFrom).toBeGreaterThan(b.realText);
  expect(b.realUnderlineTo).toBeLessThanOrEqual(real.toMs - 500);
});

test("the small print says which part is real", () => {
  const { film, tall } = SMALL_PRINT_A;
  for (const lines of [film, tall]) {
    expect(lines.join(" ")).toMatch(/La otra es real.*RTX 5070/);
  }
  // The tall cut of B has no comment in it, only Aedo's voice.
  expect(SMALL_PRINT_B.film.join(" ")).toMatch(/The comment.*real.*RTX 5070/);
  expect(SMALL_PRINT_B.tall.join(" ")).not.toMatch(/comment/);
  expect(SMALL_PRINT_B.tall.join(" ")).toMatch(/voice is real.*RTX 5070/);
});

test("the clips have as many frames as the films believe", () => {
  // Past its last frame a clip holds it, so a wrong count would go unseen.
  for (const { file, frames } of [WHATSAPP, DICTATION]) {
    const said = spawnSync(
      "node_modules/@remotion/compositor-win32-x64-msvc/ffmpeg.exe",
      ["-i", `public/${file}`, "-map", "0:v", "-c", "copy", "-f", "null", "-"],
    ).stderr.toString();
    expect(
      Number(
        said
          .match(/frame=\s*(\d+)/g)!
          .at(-1)!
          .match(/\d+/),
      ),
    ).toBe(frames);
  }
});

test("B: the name is the one on the page, the one written, and not the one heard", () => {
  const name = DICTATION.says.split(" ").at(-2)!;
  expect(HEADING.says).toEndWith(name);
  expect(DICTATION.withoutScreen).not.toContain(name);
  // Nothing else in the sentence depended on the screen.
  const heard = DICTATION.withoutScreen.split(" ").at(-2)!;
  expect(DICTATION.withoutScreen.replace(heard, name)).toBe(DICTATION.says);
  expect(NAMES_B.heard).toContain(`“${heard}”`);
  expect(existsSync(`public/${HEADING.file}`)).toBe(true);
});

test("B: the string is straight: the name on the page is over the name written", () => {
  const { names } = WIDE_B.real!;
  const middle = ({ x, width }: { x: number; width: number }) => x + width / 2;
  const onPage =
    names.heading.left + middle(HEADING.name) * names.heading.scale;
  const written =
    names.window.left +
    (middle(DICTATION.marks.name) - names.view.x) * names.view.scale;
  expect(Math.abs(onPage - names.string.x)).toBeLessThanOrEqual(1);
  expect(Math.abs(written - names.string.x)).toBeLessThanOrEqual(1);
  fits(DICTATION, names.view, names.window);
});

test("B: page, string, comment: each after the last, with time to read both lines", () => {
  const b = beatsB(B);
  const names = shot(timelineB(B), "names");
  expect(b.namesMove.fromMs).toBe(names.fromMs);
  expect(b.namesPage.fromMs).toBeGreaterThanOrEqual(b.namesMove.toMs);
  expect(b.namesString.fromMs).toBeGreaterThanOrEqual(b.namesPage.toMs);
  expect(b.namesComment.fromMs).toBeGreaterThanOrEqual(b.namesString.toMs);
  expect(b.namesHeard - names.fromMs).toBeGreaterThanOrEqual(
    readMs(NAMES_B.line),
  );
  expect(names.toMs - b.namesHeard).toBeGreaterThanOrEqual(
    readMs(NAMES_B.heard),
  );
  const pluck = cuesB(B).find((c) => c.why.includes("the name"))!;
  expect(pluck.atMs).toBe(b.namesString.toMs);
});

test("B: who doesn't want the screen read is told it is off", () => {
  expect(SMALL_PRINT_B.film.join(" ")).toMatch(/screen.* off until you turn/);
  expect(SMALL_PRINT_B.tall.join(" ")).not.toMatch(/screen/);
});

test("B: the dictation is dubbed, and says so while it is heard and at the end", () => {
  expect(REAL_LABEL_B).toMatch(/Dubbed by an AI voice/);
  expect(SMALL_PRINT_B.film.join(" ")).toMatch(/[Dd]ictation dubbed by AI/);
  // That line is about the comment and Aedo, no longer about the person.
  expect(SMALL_PRINT_B.film.join(" ")).not.toMatch(/both voices are real/);
  // The person who dictated asked not to be heard.
  expect(readdirSync("public/takes").filter((f) => f.endsWith(".wav"))).toEqual(
    ["closing.wav", "dub.wav", "read.wav"],
  );
});

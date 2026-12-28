// Mixes one film's sound as Remotion will, then checks that every hit is there,
// on its frame and at its volume, and says how loud the whole is.
//   node scripts/check-audio.mjs a|b
import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { bundle } from "@remotion/bundler";
import { renderMedia, selectComposition } from "@remotion/renderer";
import { build } from "esbuild";
import { webpackOverride } from "../webpack-override.mjs";
import { readWav } from "./wav.mjs";

const FFMPEG = "node_modules/@remotion/compositor-win32-x64-msvc/ffmpeg.exe";
const OUT = "out/audio";
const FPS = 60;
/** Remotion spreads a one-channel file over two speakers, 3 dB down. */
const MONO_GAIN = Math.SQRT1_2;
/** How much of each hit is compared. */
const HIT_S = 0.05;
/** A hit one frame late leaves about 0 dB: as much as the hit itself. */
const MOST_LEFT_DB = -6;

const film = process.argv[2]?.toLowerCase();
if (film !== "a" && film !== "b") {
  console.error("usage: check-audio.mjs a|b");
  process.exit(2);
}
const Film = film.toUpperCase();
mkdirSync(OUT, { recursive: true });

const cueFile = join(OUT, `cues-${film}.mjs`);
const mixFile = join(OUT, `mix-${film}.wav`);
await Promise.all([
  build({
    stdin: {
      contents: `import { cues${Film} } from "./src/films/${film}/sound";
        import { ${Film} } from "./src/takes/${film}";
        export const cues = cues${Film}(${Film});`,
      resolveDir: process.cwd(),
    },
    bundle: true,
    format: "esm",
    outfile: cueFile,
    logLevel: "error",
  }),
  mix(),
]);
const { cues } = await import(pathToFileURL(cueFile).href);
const { mono, rate } = readWav(mixFile);

// What the mix should be, hit by hit. Whatever Remotion's mix has besides that
// is a sound that is late, missing or at the wrong volume.
const hits = cues
  .filter((cue) => cue.sharp)
  .map((cue) => ({
    ...cue,
    volume: cue.volume * MONO_GAIN,
    from: Math.round((cue.atMs / 1000) * FPS) * (rate / FPS),
    sound: readWav(join("public", cue.file)).mono,
  }));
const left = Float32Array.from(mono);
for (const { from, sound, volume } of hits) {
  sound.forEach((v, i) => {
    if (from + i < left.length) left[from + i] -= v * volume;
  });
}
const energy = (samples) => samples.reduce((sum, v) => sum + v * v, 1e-12);
let wrong = 0;
for (const { atMs, from, sound, volume, why } of hits) {
  const length = Math.min(sound.length, HIT_S * rate);
  const own = energy(sound.subarray(0, length)) * volume ** 2;
  const extra = energy(left.subarray(from, from + length));
  const db = 10 * Math.log10(extra / own);
  const ok = db <= MOST_LEFT_DB;
  if (!ok) wrong++;
  console.log(
    `${ok ? "ok  " : "FAIL"} ${(atMs / 1000).toFixed(3)} s  ${db.toFixed(0).padStart(4)} dB left  ${why}`,
  );
}

const { stderr } = spawnSync(FFMPEG, [
  "-hide_banner",
  "-i",
  mixFile,
  "-af",
  "loudnorm=print_format=json",
  "-f",
  "null",
  "-",
]);
const said = stderr.toString();
const loud = JSON.parse(said.slice(said.lastIndexOf("{")).split("}")[0] + "}");
console.log(
  `${hits.length - wrong} of ${hits.length} hits as written. Loudness ${loud.input_i} LUFS, true peak ${loud.input_tp} dB, ${(mono.length / rate).toFixed(2)} s, in ${mixFile}`,
);
console.log(wrong ? `${wrong} failed` : "all passed");
process.exit(wrong || !hits.length ? 1 : 0);

async function mix() {
  const serveUrl = await bundle({
    entryPoint: "src/index.ts",
    webpackOverride,
  });
  const composition = await selectComposition({ serveUrl, id: `Sound${Film}` });
  await renderMedia({
    serveUrl,
    composition,
    codec: "wav",
    outputLocation: mixFile,
    concurrency: 4,
  });
}

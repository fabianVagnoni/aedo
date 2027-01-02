// Renders one film at full quality and sets how loud it is. Refuses when its
// take is wrong or a rule of the films doesn't hold, and two of those rules are
// that a staged conversation says so on the end card and that every figure
// comes from a real recording.
//   node scripts/master.mjs FilmA|FilmB|VerticalA|VerticalB|LoopA|LoopB
//   node scripts/master.mjs FilmA --draft     to watch it, in out/drafts/
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const FFMPEG = "node_modules/@remotion/compositor-win32-x64-msvc/ffmpeg.exe";
const FILMS = ["FilmA", "FilmB", "VerticalA", "VerticalB", "LoopA", "LoopB"];
/** Without these the browser would quietly use others, and lines would break
 *  somewhere else. */
const FONTS = {
  "segoeui.ttf": "Segoe UI",
  "segoeuii.ttf": "Segoe UI Italic",
  "seguisb.ttf": "Segoe UI Semibold",
  "pala.ttf": "Palatino Linotype",
};
/** What YouTube, TikTok and the rest play at. */
const LOUDNESS = -14;
const NEAR = 1;
/** The highest true peak, with room for what AAC adds. */
const PEAK = -1.3;
const LOOP_MAX_BYTES = 8e6;
/** Browser pages drawing at once. More is faster, and each takes up to 1 GB. */
const PAGES = 3;
/** Decoded frames of the recordings kept at hand. Left alone, it takes half of
 *  whatever memory is free. */
const VIDEO_CACHE_BYTES = 512 * 1024 * 1024;

/** Why this film can't be a master, none when it can. */
export function refusals(film, problems, missingFonts) {
  return [
    ...missingFonts.map((font) => `the font ${font} is not installed`),
    ...problems.map((problem) => `takes/${film}.ts: ${problem}`),
  ];
}

/** The films' own tests, which the takes have to pass too: every line can be
 *  read, no key goes down before the film starts. Their names when they fail. */
export function brokenRules(folders) {
  const { status, stderr } = spawnSync("bun", ["test", ...folders], {
    encoding: "utf8",
  });
  if (status === 0) return [];
  const failed = [...(stderr ?? "").matchAll(/^\(fail\) (.+?)(?: \[.*\])?$/gm)];
  return failed.length
    ? failed.map(([, name]) => name)
    : ["bun test could not check the films' rules"];
}

export const outputFor = (id, draft) =>
  draft ? `out/drafts/${id}-draft.mp4` : `out/masters/${id}.mp4`;

/** One gain for the whole mix, so quiet stays quiet: no squeezing. */
export function gainFor({ loudness, peak }) {
  const wanted = LOUDNESS - loudness;
  const gainDb = Math.min(wanted, PEAK - peak);
  const short = wanted - gainDb;
  return {
    gainDb,
    reason:
      short > NEAR
        ? `${short.toFixed(1)} dB under ${LOUDNESS} LUFS: any louder and its peaks would clip`
        : null,
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  await main(process.argv.slice(2));
}

async function main(args) {
  const draft = args.includes("--draft");
  const id = args.find((arg) => !arg.startsWith("--"));
  if (!FILMS.includes(id)) {
    console.error(`usage: master.mjs ${FILMS.join("|")} [--draft]`);
    process.exit(2);
  }
  const film = id.slice(-1).toLowerCase();
  const { load } = await import("./load.mjs");
  const Film = film.toUpperCase();
  const { problems } = await load(
    `take-${id}`,
    `import { ${Film} as take } from "./src/takes/${film}";
    import { checkTake${Film} } from "./src/takes/types";
    export const problems = checkTake${Film}(take);`,
  );
  const fonts = join(process.env.WINDIR ?? "C:/Windows", "Fonts");
  const missing = Object.entries(FONTS)
    .filter(([file]) => !existsSync(join(fonts, file)))
    .map(([, name]) => name);
  const against = refusals(film, problems, missing);
  if (against.length) {
    for (const problem of against) console.error(problem);
    process.exit(1);
  }

  const broken = draft ? [] : brokenRules(["src/films", "src/takes"]);
  if (broken.length) {
    for (const rule of broken)
      console.error(`not true with these takes: ${rule}`);
    process.exit(1);
  }

  const out = outputFor(id, draft);
  const loop = id.startsWith("Loop");
  const raw = loop ? out : out.replace(/\.mp4$/, ".raw.mp4");
  mkdirSync(dirname(out), { recursive: true });
  await render(id, raw, loop);
  if (!loop) {
    const { gainDb, reason } = gainFor(measure(raw));
    ffmpeg(
      ...["-y", "-i", raw, "-c:v", "copy", "-af", `volume=${gainDb}dB`],
      ...["-c:a", "aac", "-b:a", "320k", "-movflags", "+faststart", out],
    );
    rmSync(raw);
    const { loudness, peak } = measure(out);
    console.log(
      `${out}: ${loudness} LUFS, true peak ${peak} dB${reason ? ` (${reason})` : ""}`,
    );
    if (peak > -1) fail(`the true peak is over -1 dB`);
    if (!reason && Math.abs(loudness - LOUDNESS) > NEAR) {
      fail(`it should be within ${NEAR} of ${LOUDNESS} LUFS`);
    }
  } else {
    const { size } = statSync(out);
    console.log(`${out}: ${(size / 1e6).toFixed(1)} MB, silent`);
    if (size > LOOP_MAX_BYTES) fail("a loop has to stay under 8 MB");
  }
}

function fail(message) {
  console.error(message);
  process.exit(1);
}

async function render(id, outputLocation, muted) {
  const { bundle } = await import("@remotion/bundler");
  const { renderMedia, selectComposition } = await import("@remotion/renderer");
  const { webpackOverride } = await import("../webpack-override.mjs");
  const serveUrl = await bundle({
    entryPoint: "src/index.ts",
    webpackOverride,
  });
  const composition = await selectComposition({ serveUrl, id });
  await renderMedia({
    serveUrl,
    composition,
    codec: "h264",
    crf: 16,
    pixelFormat: "yuv420p",
    colorSpace: "bt709",
    // Flat colour and small text, which JPEG smears.
    imageFormat: "png",
    audioCodec: muted ? null : "aac",
    audioBitrate: muted ? null : "320k",
    muted,
    concurrency: PAGES,
    offthreadVideoCacheSizeInBytes: VIDEO_CACHE_BYTES,
    outputLocation,
  });
}

function measure(file) {
  const said = ffmpeg(
    ...[
      "-i",
      file,
      "-vn",
      "-af",
      "loudnorm=print_format=json",
      "-f",
      "null",
      "-",
    ],
  );
  const loud = JSON.parse(
    said.slice(said.lastIndexOf("{")).split("}")[0] + "}",
  );
  return { loudness: Number(loud.input_i), peak: Number(loud.input_tp) };
}

function ffmpeg(...args) {
  const { status, stderr } = spawnSync(FFMPEG, ["-hide_banner", ...args]);
  if (status !== 0)
    fail(`ffmpeg: ${stderr.toString().trim().split("\n").at(-1)}`);
  return stderr.toString();
}

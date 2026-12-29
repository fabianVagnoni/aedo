// Draws a whole film small, a few frames a second, on timestamped pages, so it
// is judged frame by frame and not from a few chosen stills. Also says where
// nothing moves for over a second: fine while there is text to read.
//   node scripts/review.mjs <composition> [frames per second]
import { mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { bundle } from "@remotion/bundler";
import { renderFrames, selectComposition } from "@remotion/renderer";
import { webpackOverride } from "../webpack-override.mjs";

const PER_SHEET = 30;
const STILL_S = 1;

const id = process.argv[2];
const perSecond = Number(process.argv[3] ?? 5);
if (!id) {
  console.error("usage: review.mjs <composition> [frames per second]");
  process.exit(2);
}
const out = `out/review/${id}`;
const frames = join(out, "frames");
rmSync(out, { recursive: true, force: true });
mkdirSync(frames, { recursive: true });

const serveUrl = await bundle({ entryPoint: "src/index.ts", webpackOverride });
const composition = await selectComposition({ serveUrl, id });
/** Tall frames fit twice as many in a row. */
const columns = composition.height > composition.width ? 10 : 5;
const step = Math.round(composition.fps / perSecond);
await renderFrames({
  serveUrl,
  composition,
  inputProps: {},
  outputDir: frames,
  imageFormat: "png",
  everyNthFrame: step,
  scale: 0.25,
  concurrency: 8,
  muted: true,
  onStart: () => {},
  onFrameUpdate: () => {},
});

const files = readdirSync(frames).sort((a, b) => numberIn(a) - numberIn(b));
const images = files.map((file) => readFileSync(join(frames, file)));
const second = (i) => (i * step) / composition.fps;

let from = 0;
for (let i = 1; i <= images.length; i++) {
  if (i < images.length && images[i].equals(images[from])) continue;
  if (second(i) - second(from) > STILL_S) {
    console.log(
      `still from ${second(from).toFixed(1)} to ${second(i).toFixed(1)} s`,
    );
  }
  from = i;
}

const { chromium } = createRequire(
  new URL("../../package.json", import.meta.url),
)("playwright");
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1960, height: 800 } });
let sheets = 0;
for (let at = 0; at < images.length; at += PER_SHEET) {
  const cells = images
    .slice(at, at + PER_SHEET)
    .map(
      (image, i) =>
        `<figure><img src="data:image/png;base64,${image.toString("base64")}"><figcaption>${second(at + i).toFixed(1)}</figcaption></figure>`,
    );
  await page.setContent(
    `<style>body{margin:0;padding:10px;background:#dfe1e3;display:grid;grid-template-columns:repeat(${columns},1fr);gap:10px}figure{margin:0}img{width:100%;display:block}figcaption{font:20px Consolas}</style>${cells.join("")}`,
  );
  await page.screenshot({
    path: `${out}/sheet-${++sheets}.png`,
    fullPage: true,
  });
}
await browser.close();
console.log(`${images.length} frames on ${sheets} pages in ${out}`);

function numberIn(name) {
  return Number(name.match(/\d+/)[0]);
}

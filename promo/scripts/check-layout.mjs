// Draws one frame of every shot and checks its text: nothing leaves the frame,
// nothing covers a line, nothing is too small, and Aedo's card ends on its true
// last line however long the message was. In film B, Sam's message must not
// move by a pixel when the ground changes. In the tall cuts, nothing to read is
// where the apps put their own buttons.
//   node scripts/check-layout.mjs [shot ...]
import { mkdirSync, readFileSync } from "node:fs";
import { bundle } from "@remotion/bundler";
import {
  openBrowser,
  renderStill,
  selectComposition,
} from "@remotion/renderer";
import { PNG } from "pngjs";
import { webpackOverride } from "../webpack-override.mjs";
import { load } from "./load.mjs";
import { SHOTS, TALL_SHOTS } from "./shots.mjs";

const OUT = "out/stills";
const MIN_PX = 40;
/** A phone shows 1080 px of a tall video as wide as 1920 px of a wide one, so
 *  the same px are 1.8 times as big. */
const TALL_MIN_PX = 28;
/** What TikTok, Reels and Shorts leave free of a 1920 px tall frame. */
const FREE = { top: 220, bottom: 1520 };
/** Measured sizes come out a hair off. */
const ROUNDING = 0.1;
/** Words in the message: as in the take, and two that change every line break. */
const LENGTHS = [null, 120, 420];
/** Sam's half of the email (MailWindow.tsx), between its round corners. */
const SAM = { x: 120, y: 132, width: 1680, height: 180 };

const only = process.argv.slice(2);
const jobs = [
  ...LENGTHS.flatMap((words) =>
    SHOTS.a.map((id) => ({ film: "a", id, words })),
  ),
  ...SHOTS.b.map((id) => ({ film: "b", id, words: null })),
  ...LENGTHS.flatMap((words) =>
    TALL_SHOTS.a.map((id) => ({ film: "a", id, words, tall: true })),
  ),
  ...TALL_SHOTS.b.map((id) => ({ film: "b", id, words: null, tall: true })),
]
  .map((job) => ({
    ...job,
    shot: `${job.tall ? "tall-" : ""}${job.film}-${job.id}`,
  }))
  .filter(({ shot }) => !only.length || only.includes(shot));

mkdirSync(OUT, { recursive: true });
const [serveUrl, browser] = await Promise.all([
  bundle({ entryPoint: "src/index.ts", webpackOverride }),
  openBrowser("chrome"),
]);
const results = [];
const extra = [];
const queue = [...jobs];
await Promise.all([...Array.from({ length: 4 }, work), groundChange()]);
await browser.close({ silent: true });

let failed = 0;
for (const job of [...jobs, ...extra]) {
  const { name, problems } = results.find((r) => r.job === job);
  if (problems.length) failed++;
  console.log(`${problems.length ? "FAIL" : "ok  "} ${name}`);
  for (const problem of problems) console.log(`       ${problem}`);
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

async function work() {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const name = `${job.shot}${job.words ? `-${job.words}` : ""}`;
    results.push({ job, name, problems: await check(job, name) });
  }
}

async function check({ film, id, words, tall = false }, name) {
  const cut = tall ? "tall" : "film";
  const inputProps = { film, cut, id, words, probe: true };
  let layout = null;
  try {
    const composition = await selectComposition({
      serveUrl,
      id: tall ? "StillTall" : "Still",
      inputProps,
      puppeteerInstance: browser,
    });
    await renderStill({
      serveUrl,
      composition,
      inputProps,
      output: `${OUT}/${name}.png`,
      puppeteerInstance: browser,
      onBrowserLog: ({ text }) => {
        if (text.startsWith("LAYOUT ")) layout = JSON.parse(text.slice(7));
      },
    });
  } catch (error) {
    return [error.message.split("\n")[0]];
  }
  if (!layout) return ["the frame never said where its text is"];
  const problems = [];
  if (layout.texts.every((t) => t.small)) problems.push("nothing to read");
  const minPx = tall ? TALL_MIN_PX : MIN_PX;
  for (const t of layout.texts) {
    if (tall && t.line && (t.top < FREE.top || t.bottom > FREE.bottom)) {
      problems.push(`under the app's buttons: "${t.text}"`);
    }
    if (t.line && !t.inFrame) problems.push(`leaves the frame: "${t.text}"`);
    else if (!t.small && t.cutSideways) problems.push(`cut off: "${t.text}"`);
    if (t.covered) problems.push(`covered: "${t.text}"`);
    if (!t.small && t.px < minPx - ROUNDING) {
      problems.push(`only ${t.px.toFixed(1)} px: "${t.text}"`);
    }
  }
  if (id === "end" && layout.lastLineShown !== true) {
    problems.push("the message's last line can't be read");
  }
  return problems;
}

/** The last frame before film B turns terracotta and the first one after. */
async function groundChange() {
  const job = "b-ground";
  if (only.length && !only.includes(job)) return;
  extra.push(job);
  const problems = [];
  try {
    const composition = await selectComposition({
      serveUrl,
      id: "FilmB",
      puppeteerInstance: browser,
    });
    const { changeMs } = await load(
      "ground",
      `import { beatsB } from "./src/films/b/beats";
      import { B } from "./src/takes/b";
      export const changeMs = beatsB(B).talkKeys[1];`,
    );
    const change = Math.ceil((changeMs / 1000) * composition.fps - 1e-6);
    const [before, after] = await Promise.all(
      [change - 1, change].map(async (frame) => {
        const output = `${OUT}/b-ground-${frame === change ? "after" : "before"}.png`;
        await renderStill({
          serveUrl,
          composition,
          frame,
          output,
          puppeteerInstance: browser,
        });
        return PNG.sync.read(readFileSync(output));
      }),
    );
    const at = (image, x, y) =>
      image.data.readUInt32BE((y * image.width + x) * 4);
    if (at(before, 5, 5) === at(after, 5, 5)) {
      problems.push("the ground did not change");
    }
    let moved = 0;
    for (let y = SAM.y; y < SAM.y + SAM.height; y++) {
      for (let x = SAM.x; x < SAM.x + SAM.width; x++) {
        if (at(before, x, y) !== at(after, x, y)) moved++;
      }
    }
    if (moved) problems.push(`${moved} pixels of Sam's message changed`);
  } catch (error) {
    problems.push(error.message.split("\n")[0]);
  }
  results.push({ job, name: job, problems });
}

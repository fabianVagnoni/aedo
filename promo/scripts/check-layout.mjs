// Draws one frame of every shot and checks its text: nothing leaves the frame,
// nothing covers a line, nothing is too small, and Aedo's card ends on its true
// last line however long the message was.
//   node scripts/check-layout.mjs [shot ...]
import { mkdirSync } from "node:fs";
import { bundle } from "@remotion/bundler";
import {
  openBrowser,
  renderStill,
  selectComposition,
} from "@remotion/renderer";
import { webpackOverride } from "../webpack-override.mjs";
import { SHOTS } from "./shots.mjs";

const OUT = "out/stills";
const MIN_PX = 40;
/** Measured sizes come out a hair off. */
const ROUNDING = 0.1;
/** Words in the message: as in the take, and two that change every line break. */
const LENGTHS = [null, 120, 420];

const only = process.argv.slice(2);
const jobs = [
  ...LENGTHS.flatMap((words) =>
    SHOTS.a.map((id) => ({ film: "a", id, words })),
  ),
  ...SHOTS.b.map((id) => ({ film: "b", id, words: null })),
].filter((job) => !only.length || only.includes(`${job.film}-${job.id}`));

mkdirSync(OUT, { recursive: true });
const [serveUrl, browser] = await Promise.all([
  bundle({ entryPoint: "src/index.ts", webpackOverride }),
  openBrowser("chrome"),
]);
const results = [];
const queue = [...jobs];
await Promise.all(Array.from({ length: 4 }, work));
await browser.close({ silent: true });

let failed = 0;
for (const job of jobs) {
  const { name, problems } = results.find((r) => r.job === job);
  if (problems.length) failed++;
  console.log(`${problems.length ? "FAIL" : "ok  "} ${name}`);
  for (const problem of problems) console.log(`       ${problem}`);
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

async function work() {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const { film, id, words } = job;
    const name = `${film}-${id}${words ? `-${words}` : ""}`;
    results.push({ job, name, problems: await check(film, id, words, name) });
  }
}

async function check(film, id, words, name) {
  const inputProps = { film, id, words, probe: true };
  let layout = null;
  try {
    const composition = await selectComposition({
      serveUrl,
      id: "Still",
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
  for (const t of layout.texts) {
    if (t.line && !t.inFrame) problems.push(`leaves the frame: "${t.text}"`);
    if (t.covered) problems.push(`covered: "${t.text}"`);
    if (!t.small && t.px < MIN_PX - ROUNDING) {
      problems.push(`only ${t.px.toFixed(1)} px: "${t.text}"`);
    }
  }
  if (id === "end" && layout.lastLineShown !== true) {
    problems.push("the message's last line can't be read");
  }
  return problems;
}

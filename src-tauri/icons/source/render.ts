// Renders Aedo's icons from the SVGs beside this file, in Chromium
// through Playwright (a dev dependency):
//
//   bun src-tauri/icons/source/render.ts
//   bun run tauri icon src-tauri/icons/logo.png
//
// The first writes icons/logo.png (1024 px) and the tray icons in
// resources/; the second makes every app and installer icon from logo.png.
import { chromium } from "playwright";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const here = import.meta.dir;
const icons = join(here, "..");
const resources = join(here, "..", "..", "resources");

// Tray file names are upstream's. "Dark" theme icons are white, "light"
// (`_dark`) black, "colored" the brand terracotta.
const WHITE = "#ffffff";
const BLACK = "#000000";
const TERRACOTTA = "#b4532f";
const TRAY: [svg: string, color: string, out: string][] = [
  ["tray-idle.svg", WHITE, "tray_idle.png"],
  ["tray-idle.svg", BLACK, "tray_idle_dark.png"],
  ["tray-idle.svg", TERRACOTTA, "handy.png"],
  ["tray-recording.svg", WHITE, "tray_recording.png"],
  ["tray-recording.svg", BLACK, "tray_recording_dark.png"],
  ["tray-recording.svg", TERRACOTTA, "recording.png"],
  ["tray-working.svg", WHITE, "tray_transcribing.png"],
  ["tray-working.svg", BLACK, "tray_transcribing_dark.png"],
  ["tray-working.svg", TERRACOTTA, "transcribing.png"],
  ["tray-warning.svg", WHITE, "tray_idle_warning.png"],
  ["tray-warning.svg", BLACK, "tray_idle_warning_dark.png"],
  ["tray-warning.svg", TERRACOTTA, "handy_warning.png"],
];

const browser = await chromium.launch();
const page = await browser.newPage();

const render = async (
  svg: string,
  size: number,
  color: string,
  out: string,
) => {
  await page.setViewportSize({ width: size, height: size });
  const markup = readFileSync(join(here, svg), "utf8");
  await page.setContent(
    `<html><body style="margin:0;background:transparent;color:${color}">${markup}</body></html>`,
  );
  await page
    .locator("svg")
    .first()
    .screenshot({ path: out, omitBackground: true });
  console.log(out);
};

await render("app-icon.svg", 1024, WHITE, join(icons, "logo.png"));
for (const [svg, color, out] of TRAY)
  await render(svg, 64, color, join(resources, out));

await browser.close();

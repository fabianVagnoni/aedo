// Lays finished stills out on one page per film.
//   node scripts/sheet.mjs
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { SHOTS } from "./shots.mjs";

const { chromium } = createRequire(
  new URL("../../package.json", import.meta.url),
)("playwright");
const browser = await chromium.launch();
await Promise.all(
  Object.entries(SHOTS).map(async ([film, ids]) => {
    const files = ids
      .map((id) => `out/stills/${film}-${id}.png`)
      .filter(existsSync);
    const page = await browser.newPage({
      viewport: { width: 2000, height: 800 },
    });
    await page.setContent(
      `<body style="margin:0;padding:20px;background:#dfe1e3;display:grid;grid-template-columns:1fr 1fr;gap:20px">${files
        .map(
          (file) =>
            `<img style="width:100%;display:block" src="data:image/png;base64,${readFileSync(file).toString("base64")}">`,
        )
        .join("")}</body>`,
    );
    await page.screenshot({
      path: `out/film-${film}-stills.png`,
      fullPage: true,
    });
  }),
);
await browser.close();

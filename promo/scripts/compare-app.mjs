// Is the interface in the films the app's own? Draws each fixture twice, once in
// the app's real page (its production build) and once through Remotion, and
// compares the pixels.
//   node scripts/compare-app.mjs card            pixels against the app's page
//   node scripts/compare-app.mjs card --order    same frames whatever the order
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { extname, join } from "node:path";
import { bundle } from "@remotion/bundler";
import {
  openBrowser,
  renderFrames,
  renderStill,
  selectComposition,
} from "@remotion/renderer";
import { build } from "esbuild";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";
import { webpackOverride } from "../webpack-override.mjs";
import { CARDS, PILLS } from "./fixtures.mjs";

const SCALE = 4;
// The card matches to the pixel, so this only leaves room for rounding.
const MAX_DIFFERENT = 0.0005;
const OUT = "out/compare";
const APP_BUILD = "out/app";

const KINDS = {
  card: {
    page: "/src/voicenote/index.html",
    fixtures: CARDS,
    composition: "AppCard",
    props: (f) => ({
      note: f.note,
      lang: "es",
      scale: SCALE,
      scroll: f.scroll,
    }),
    viewport: () => ({ width: 360, height: 360 }),
    // Runs in the app's page. Returns the window height the app asks for.
    drive: async (f) => {
      await window.promo.driveCard(f.note);
      return window.promo.cardHeight();
    },
    settle: (f) => {
      const scroller = document.querySelector(".overflow-y-auto");
      scroller.scrollTop = f.scroll * scroller.scrollHeight;
    },
    order: "AppCardOrder",
  },
  pill: {
    page: "/src/overlay/index.html",
    fixtures: PILLS,
    composition: "AppPill",
    props: (state) => ({ state, lang: "en", scale: SCALE }),
    // The overlay's window sizes (src-tauri/src/overlay.rs).
    viewport: (state) =>
      state.mode === "reading"
        ? { width: 266, height: 50 }
        : { width: 400, height: 120 },
    drive: (state) => window.promo.drivePill(state),
    settle: (state) =>
      window.promo.seekAnimations(document.body, state.sinceMs),
    order: "AppPillOrder",
  },
};

const kindName = process.argv[2];
const kind = KINDS[kindName];
if (!kind) {
  console.error(
    `usage: compare-app.mjs ${Object.keys(KINDS).join("|")} [--order]`,
  );
  process.exit(2);
}

mkdirSync(OUT, { recursive: true });
let failed = 0;
const orderOnly = process.argv.includes("--order");
const [serveUrl, browser, reference] = await Promise.all([
  bundle({ entryPoint: "src/index.ts", webpackOverride }),
  openBrowser("chrome"),
  orderOnly ? null : appPages(),
]);

if (orderOnly) await order();
else await pixels();

await browser.close({ silent: true });
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);

async function pixels() {
  for (const [name, fixture] of Object.entries(kind.fixtures)) {
    const want = reference[name];
    const file = join(OUT, `${kindName}-${name}-film.png`);
    const inputProps = kind.props(fixture);
    const composition = await selectComposition({
      serveUrl,
      id: kind.composition,
      inputProps,
      puppeteerInstance: browser,
    });
    await renderStill({
      serveUrl,
      composition,
      output: file,
      inputProps,
      puppeteerInstance: browser,
      chromiumOptions: {},
    });
    const got = crop(PNG.sync.read(readFileSync(file)));
    writeFileSync(file, PNG.sync.write(got));
    if (got.width !== want.width || got.height !== want.height) {
      failed++;
      console.log(
        `FAIL ${name}: film ${got.width}x${got.height}, app ${want.width}x${want.height}`,
      );
      continue;
    }
    const diff = new PNG({ width: want.width, height: want.height });
    const n = pixelmatch(
      want.data,
      got.data,
      diff.data,
      want.width,
      want.height,
      { threshold: 0.1 },
    );
    writeFileSync(
      join(OUT, `${kindName}-${name}-diff.png`),
      PNG.sync.write(diff),
    );
    const share = n / (want.width * want.height);
    const ok = share <= MAX_DIFFERENT;
    if (!ok) failed++;
    console.log(
      `${ok ? "ok  " : "FAIL"} ${name}: ${(share * 100).toFixed(3)}% of pixels differ`,
    );
  }
}

// The app's real pages, with the film's mock backend in place of Rust.
async function appPages() {
  const root = createRequire(new URL("../../package.json", import.meta.url));
  const { chromium } = root("playwright");
  await buildApp();
  const server = await serve(APP_BUILD);
  const backend = await build({
    stdin: {
      contents: `import * as promo from "./src/app/backend.ts"; promo.installBackend(); promo.setLanguage("${kindName === "card" ? "es" : "en"}"); window.promo = promo;`,
      resolveDir: process.cwd(),
    },
    bundle: true,
    write: false,
    format: "iife",
    alias: { "@": "../src" },
  });
  // Playwright hides scrollbars. The app shows its own.
  const chrome = await chromium.launch({
    ignoreDefaultArgs: ["--hide-scrollbars"],
  });
  const images = {};
  try {
    await Promise.all(
      Object.entries(kind.fixtures).map(async ([name, fixture]) => {
        const page = await chrome.newPage({
          viewport: kind.viewport(fixture),
          deviceScaleFactor: SCALE,
        });
        page.setDefaultTimeout(10_000);
        page.on("pageerror", (e) =>
          console.log(`app page, ${name}: ${e.message}`),
        );
        await page.addInitScript(backend.outputFiles[0].text);
        await page.goto(
          `http://127.0.0.1:${server.address().port}${kind.page}`,
        );
        await page.waitForFunction((k) => window.promo.ready(k), kindName);
        const height = await page.evaluate(kind.drive, fixture);
        if (height)
          await page.setViewportSize({ ...kind.viewport(fixture), height });
        await page.evaluate(kind.settle, fixture);
        const png = await page.screenshot({
          omitBackground: true,
          path: join(OUT, `${kindName}-${name}-app.png`),
        });
        images[name] = crop(PNG.sync.read(png));
      }),
    );
  } finally {
    await chrome.close();
    server.close();
  }
  return images;
}

// The app as people run it, built once and again whenever its source changes.
// It goes into this folder's own out/, so the app's dist/ stays as it was.
async function buildApp() {
  const newest = Math.max(
    ...[
      "../src",
      "../index.html",
      "../vite.config.ts",
      "../package.json",
    ].flatMap((p) =>
      statSync(p).isDirectory()
        ? readdirSync(p, { recursive: true }).map(
            (f) => statSync(join(p, f)).mtimeMs,
          )
        : [statSync(p).mtimeMs],
    ),
  );
  const built = join(APP_BUILD, "index.html");
  if (existsSync(built) && statSync(built).mtimeMs > newest) return;
  const vite = await import(
    new URL("../../node_modules/vite/dist/node/index.js", import.meta.url)
  );
  await vite.build({
    root: join(process.cwd(), ".."),
    configFile: join(process.cwd(), "../vite.config.ts"),
    logLevel: "error",
    build: {
      outDir: join(process.cwd(), APP_BUILD),
      emptyOutDir: true,
      chunkSizeWarningLimit: 1e5,
    },
  });
}

function serve(dir) {
  const types = {
    ".html": "text/html",
    ".js": "text/javascript",
    ".css": "text/css",
    ".woff2": "font/woff2",
    ".svg": "image/svg+xml",
  };
  const server = createServer((req, res) => {
    const file = join(
      dir,
      decodeURIComponent(new URL(req.url, "http://x").pathname),
    );
    if (!existsSync(file) || !statSync(file).isFile())
      return res.writeHead(404).end();
    res
      .writeHead(200, {
        "content-type": types[extname(file)] ?? "application/octet-stream",
      })
      .end(readFileSync(file));
  });
  return new Promise((resolve) =>
    server.listen(0, "127.0.0.1", () => resolve(server)),
  );
}

async function order() {
  const composition = await selectComposition({
    serveUrl,
    id: kind.order,
    inputProps: {},
    puppeteerInstance: browser,
  });
  const run = async (concurrency) => {
    const outputDir = join(OUT, `${kindName}-order-${concurrency}`);
    rmSync(outputDir, { recursive: true, force: true });
    await renderFrames({
      serveUrl,
      composition,
      inputProps: {},
      outputDir,
      concurrency,
      imageFormat: "png",
      onStart: () => {},
      onFrameUpdate: () => {},
      puppeteerInstance: browser,
    });
    return outputDir;
  };
  const [one, four] = [await run(1), await run(4)];
  const files = readdirSync(one);
  const different = files.filter(
    (f) => !readFileSync(join(one, f)).equals(readFileSync(join(four, f))),
  );
  const distinct = new Set(
    files.map((f) => readFileSync(join(one, f)).toString("base64")),
  ).size;
  if (
    files.length !== composition.durationInFrames ||
    different.length ||
    distinct < 2
  )
    failed++;
  console.log(
    `${files.length} frames, ${distinct} distinct, ${different.length} change with the order`,
  );
}

// Drops fully transparent rows and columns at the right and bottom edges.
function crop(png) {
  let w = 0;
  let h = 0;
  for (let y = 0; y < png.height; y++)
    for (let x = 0; x < png.width; x++)
      if (png.data[(y * png.width + x) * 4 + 3]) {
        w = Math.max(w, x + 1);
        h = Math.max(h, y + 1);
      }
  const out = new PNG({ width: w, height: h });
  PNG.bitblt(png, out, 0, 0, w, h, 0, 0);
  return out;
}

import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "esbuild";

/** Runs a few lines of the films' TypeScript, written as if in this folder's
 *  parent, and gives back what they export. */
export async function load(name, contents) {
  mkdirSync("out/load", { recursive: true });
  const outfile = join("out/load", `${name}.mjs`);
  await build({
    stdin: { contents, resolveDir: process.cwd() },
    bundle: true,
    format: "esm",
    outfile,
    logLevel: "error",
  });
  return import(pathToFileURL(outfile).href);
}

import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { brokenRules, gainFor, outputFor, refusals } from "./master.mjs";

const run = (args, env = {}) =>
  spawnSync("node", ["scripts/master.mjs", ...args], {
    env: { ...process.env, ...env },
    encoding: "utf8",
  });

test("a draft take makes no master", () => {
  expect(refusals("a", { final: false, problems: [] }, [])).toEqual([
    "takes/a.ts is a draft: record the real app first",
  ]);
  expect(refusals("b", { final: true, problems: [] }, [])).toEqual([]);
});

test("neither does a final take with something wrong in it", () => {
  const said = refusals("b", { final: true, problems: ["no text"] }, []);
  expect(said).toEqual(["takes/b.ts: no text"]);
});

test("a computer without the fonts is told which ones", () => {
  const empty = mkdtempSync(join(tmpdir(), "no-fonts-"));
  const { status, stderr } = run(["FilmA"], { WINDIR: empty });
  expect(status).toBe(1);
  expect(stderr).toContain("Segoe UI");
  expect(stderr).toContain("Palatino Linotype");
});

test("a film that doesn't exist is not rendered", () => {
  const { status, stderr } = run(["FilmC"]);
  expect(status).toBe(2);
  expect(stderr).toContain("FilmA");
});

test("a draft can be watched, but never lands among the masters", () => {
  expect(outputFor("FilmA", true)).toBe("out/drafts/FilmA-draft.mp4");
  expect(outputFor("FilmA", false)).toBe("out/masters/FilmA.mp4");
});

test("the mix goes up to -14 LUFS when its peaks leave room", () => {
  const { gainDb, reason } = gainFor({ loudness: -18.7, peak: -6.5 });
  expect(gainDb).toBeCloseTo(4.7, 5);
  expect(reason).toBeNull();
});

test("peaks stay under -1 dB, and it says why the mix is quieter", () => {
  const { gainDb, reason } = gainFor({ loudness: -19.75, peak: -3.67 });
  expect(-3.67 + gainDb).toBeLessThan(-1);
  expect(reason).toMatch(/peaks/);
});

test("a mix that is too loud comes down", () => {
  expect(gainFor({ loudness: -10, peak: -0.2 }).gainDb).toBeCloseTo(-4, 5);
});

test("a take that breaks one of the films' rules makes no master", () => {
  const folder = mkdtempSync(join(tmpdir(), "rules-"));
  const rule = (name, holds) =>
    writeFileSync(
      join(folder, `${name}.test.js`),
      `import { expect, test } from "bun:test";
      test("${name} holds", () => expect(${holds}).toBe(true));`,
    );
  rule("good", true);
  expect(brokenRules([folder])).toEqual([]);
  rule("bad", false);
  expect(brokenRules([folder])).toEqual(["bad holds"]);
});

test("rules that can't be checked count as broken", () => {
  expect(brokenRules([join(tmpdir(), "no-such-rules")])).toHaveLength(1);
});

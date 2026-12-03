import assert from "node:assert/strict";
import { CURATED_ASR, picksFor } from "@/lib/models/catalog";
import { PARAKEET_V3, autoPick, firstRunModel } from "./autoPick";
import en from "@/i18n/locales/en/translation.json";
import es from "@/i18n/locales/es/translation.json";

/* ---------- the model first run downloads ---------- */

const parakeet = CURATED_ASR.find((m) => m.id === "parakeet-tdt-0.6b-v3");
assert.ok(parakeet, "Parakeet v3 is in the catalog");
const models = (languages: string[]) => ({
  catalogFor: (infoId: string) =>
    infoId === PARAKEET_V3 ? parakeet : undefined,
  picks: picksFor(languages, () => true),
});
const pick = (languages: string[]) => autoPick(models(languages), languages);

// Parakeet v3 for every language it hears.
assert.equal(pick(["en"]), parakeet.id);
assert.equal(pick(["es", "en"]), parakeet.id);
assert.equal(pick(["de", "fr", "en"]), parakeet.id);
// Otherwise the catalog's own pick for those languages.
const japanese = pick(["ja"]);
assert.ok(japanese && japanese !== parakeet.id, `ja picks ${japanese}`);
assert.equal(japanese, picksFor(["ja"], () => true)[0]?.model.id);
// Without Parakeet in the app, the catalog's pick.
assert.equal(
  autoPick(
    { catalogFor: () => undefined, picks: picksFor(["en"], () => true) },
    ["en"],
  ),
  picksFor(["en"], () => true)[0]?.model.id,
);

/* ---------- the model once the list and settings are in ---------- */

const neverPicks = () => assert.fail("picks only without a download");
// A download a quit cut off resumes; it no longer waits for Retry.
assert.deepEqual(firstRunModel("m", "none", undefined, neverPicks), {
  start: "m",
});
// Running, checking or on disk: left alone. A failed one waits for Retry.
for (const state of ["downloading", "checking", "ready", "failed"] as const)
  assert.equal(firstRunModel("m", state, undefined, neverPicks), null);
// A download the app no longer offers: nothing to resume.
assert.equal(firstRunModel("m", undefined, undefined, neverPicks), null);
// No download yet: keep a selected model on disk, else the auto-pick.
assert.deepEqual(firstRunModel(null, undefined, "on-disk", neverPicks), {
  keep: "on-disk",
});
assert.deepEqual(
  firstRunModel(null, undefined, undefined, () => "p"),
  {
    start: "p",
  },
);
assert.equal(
  firstRunModel(null, undefined, undefined, () => undefined),
  null,
);

/* ---------- Welcome's promise ---------- */

const { welcomeTitleKey } = await import("./welcomeTitle");
const lookup = (strings: object, key: string) =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) => (node as Record<string, unknown>)?.[part],
      strings,
    );
for (const strings of [en, es]) {
  const withRead = lookup(strings, welcomeTitleKey(true));
  const without = lookup(strings, welcomeTitleKey(false));
  assert.equal(typeof withRead, "string");
  assert.equal(typeof without, "string");
  // Without read aloud, no promise to hear the selection.
  assert.notEqual(without, withRead);
  assert.doesNotMatch(without as string, /hear|o[ií]r/i);
}

/* ---------- the steps ---------- */

// The store reads the saved progress (and the system's languages) on import.
const saved = new Map<string, string>();
Object.assign(globalThis, {
  window: globalThis,
  localStorage: {
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => saved.set(key, value),
    removeItem: (key: string) => saved.delete(key),
  },
});
// Someone who quit on a screen first run no longer has.
saved.set(
  "handy.onboarding",
  JSON.stringify({ step: "demo", returnTo: "model" }),
);
const {
  STEP_ORDER,
  restoredStep,
  useOnboardingStore,
  visibleSteps,
  stepProgress,
} = await import("./onboardingStore");

assert.deepEqual(STEP_ORDER, ["welcome", "permissions", "try", "read", "done"]);
// The model and demo screens are gone: Try it comes back instead.
assert.equal(useOnboardingStore.getState().step, "try");
// A detour back to a screen that's gone just ends.
assert.equal(useOnboardingStore.getState().returnTo, null);
assert.equal(restoredStep("model"), "try");
assert.equal(restoredStep("demo"), "try");
for (const step of STEP_ORDER) assert.equal(restoredStep(step), step);
assert.equal(restoredStep("bogus"), null);
assert.equal(restoredStep(3), null);

// Read aloud is tried right after dictation.
assert.equal(STEP_ORDER[STEP_ORDER.indexOf("try") + 1], "read");
assert.equal(STEP_ORDER[STEP_ORDER.length - 1], "done");

// The dashes: one per screen shown, the same count on each, a different
// one lit on each. Permissions and Try read come and go together with
// what the system needs.
for (const permissions of [true, false])
  for (const readAloud of [true, false]) {
    const steps = visibleSteps(permissions, readAloud);
    assert.equal(steps.includes("permissions"), permissions);
    assert.equal(steps.includes("read"), readAloud);
    const shown = steps.map((step) => stepProgress(steps, step));
    assert.ok(shown.every((p) => p.count === steps.length));
    assert.deepEqual(
      shown.map((p) => p.index),
      steps.map((_, i) => i),
    );
  }
assert.deepEqual(visibleSteps(true, true), STEP_ORDER);
// A step that isn't shown is shown as the first.
assert.deepEqual(stepProgress(visibleSteps(false, true), "permissions"), {
  step: "welcome",
  index: 0,
  count: 4,
});

/* ---------- onboarding's close button ---------- */

// Its tip says where the app goes: the tray by the clock, the menu bar, the
// system tray, or with no tray icon, the taskbar (minimized).
const { closeHintKey } = await import("./closeHint");
assert.equal(closeHintKey("windows", true), "onboarding.shell.closeHint");
assert.equal(closeHintKey("macos", true), "onboarding.shell.closeHintMac");
assert.equal(closeHintKey("linux", true), "onboarding.shell.closeHintLinux");
for (const os of ["windows", "macos", "linux"] as const)
  assert.equal(closeHintKey(os, false), "onboarding.shell.closeHintNoTray");
// Until the app says whether there's a tray: a tip true either way.
for (const os of ["windows", "macos", "linux"] as const)
  assert.equal(closeHintKey(os, null), "onboarding.shell.closeHintUnknown");
for (const tray of [true, false, null])
  assert.ok(
    en.onboarding.shell[
      closeHintKey("windows", tray).split(".")[2] as "closeHint"
    ],
  );

/* ---------- language names ---------- */

// Each language by its own name, as the chips show them, in whatever UI
// language: a list, not a sentence ("English and Español" reads oddly).
const { languageList } = await import("@/lib/constants/languages");
assert.equal(languageList(["en", "es"], "en"), "English, Español");
assert.equal(languageList(["en", "es"], "es"), "English, Español");
assert.equal(languageList(["fr"], "en"), "Français");
assert.equal(languageList(["ja", "zh"], "ja"), "日本語、中文");

/* ---------- what Try read reads ---------- */

const { sentenceToRead } = await import("./readSentence");
const fallback = "Hello! This is the voice.";
assert.equal(sentenceToRead("", fallback), fallback);
assert.equal(sentenceToRead("  \n ", fallback), fallback);
assert.equal(sentenceToRead("  Hello there.  ", fallback), "Hello there.");
// Both takes, on one line.
assert.equal(
  sentenceToRead("First take.\n\nSecond take.", fallback),
  "First take. Second take.",
);
// A long note: whole sentences from its end, within the limit.
const long = Array.from({ length: 30 }, (_, i) => `Sentence ${i}.`).join(" ");
const kept = sentenceToRead(long, fallback);
assert.ok(kept.length <= 200, `${kept.length} chars`);
assert.ok(kept.startsWith("Sentence "), kept);
assert.ok(kept.endsWith("Sentence 29."), kept);
// One sentence too long to keep whole is cut at a word.
const run = "word ".repeat(80).trim();
const cut = sentenceToRead(run, fallback);
assert.ok(cut.length <= 200 && cut.endsWith("word"), cut);
console.log("onboarding tests passed");

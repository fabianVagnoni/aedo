import assert from "node:assert/strict";
import { CURATED_ASR, picksFor } from "@/lib/models/catalog";
import { PARAKEET_V3, autoPick } from "./autoPick";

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
const { STEP_ORDER, restoredStep, useOnboardingStore } = await import(
  "./onboardingStore"
);

assert.deepEqual(STEP_ORDER, ["welcome", "permissions", "try", "read", "done"]);
// The model and demo screens are gone: Try it comes back instead.
assert.equal(useOnboardingStore.getState().step, "try");
assert.equal(useOnboardingStore.getState().returnTo, "try");
assert.equal(restoredStep("model"), "try");
assert.equal(restoredStep("demo"), "try");
for (const step of STEP_ORDER) assert.equal(restoredStep(step), step);
assert.equal(restoredStep("bogus"), null);
assert.equal(restoredStep(3), null);

// Read aloud is tried right after dictation.
assert.equal(STEP_ORDER[STEP_ORDER.indexOf("try") + 1], "read");
assert.equal(STEP_ORDER[STEP_ORDER.length - 1], "done");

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

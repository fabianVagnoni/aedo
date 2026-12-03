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

console.log("onboarding tests passed");

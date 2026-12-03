import { modelMatchesLanguage } from "@handy-computer/models";
import type { CatalogModel } from "@/lib/models/catalog";
import type { useOnboardingModels } from "./useOnboardingModels";

type Models = ReturnType<typeof useOnboardingModels>;

/** Parakeet v3's Q8_0 file: the speech model first run downloads. */
export const PARAKEET_V3 =
  "handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf";

/**
 * The model to download for these languages (a catalog id): Parakeet v3 if it
 * hears every one of them, else the catalog's pick for them.
 */
export const autoPick = (
  models: {
    catalogFor: Models["catalogFor"];
    picks: { model: CatalogModel }[];
  },
  languages: string[],
): string | undefined => {
  const parakeet = models.catalogFor(PARAKEET_V3);
  if (parakeet && languages.every((l) => modelMatchesLanguage(parakeet, l)))
    return parakeet.id;
  return models.picks[0]?.model.id ?? parakeet?.id;
};

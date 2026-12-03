import { modelMatchesLanguage } from "@handy-computer/models";
import type { CatalogModel } from "@/lib/models/catalog";
import type { DownloadState, useOnboardingModels } from "./useOnboardingModels";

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

/**
 * What first run does with its model once the list and settings are in:
 * resume the download a quit cut off, keep a selected model already on disk,
 * or download the auto-pick. A download running, done or failed (it has its
 * Retry) is left alone. `state` is the download's, if the app offers it.
 */
export const firstRunModel = (
  downloadId: string | null,
  state: DownloadState["state"] | undefined,
  selectedOnDisk: string | undefined,
  pick: () => string | undefined,
): { start: string } | { keep: string } | null => {
  if (downloadId) return state === "none" ? { start: downloadId } : null;
  if (selectedOnDisk) return { keep: selectedOnDisk };
  const id = pick();
  return id ? { start: id } : null;
};

import { useModelStore } from "@/stores/modelStore";
import type { useOnboardingModels } from "./useOnboardingModels";

type Models = ReturnType<typeof useOnboardingModels>;

/**
 * Cancel the previous pick's download and start this one unless it's on disk
 * or downloading. False when the app doesn't offer the model.
 */
export const downloadPick = (
  models: Models,
  id: string,
  downloadId: string | null,
): boolean => {
  const model = models.offered.find((m) => m.id === id);
  const info = model && models.infoFor(model);
  if (!model || !info) return false;
  const previous = models.offered.find((m) => m.id === downloadId);
  const previousInfo = previous && models.infoFor(previous);
  if (
    previousInfo &&
    previousInfo.id !== info.id &&
    models.downloadState(previous).state === "downloading"
  )
    useModelStore.getState().cancelDownload(previousInfo.id);
  // A new pick, a retry after a failed download, or one a quit cut off.
  // Read live: this render's state may predate a start just made.
  const live = useModelStore.getState();
  const running =
    live.downloadingModels[info.id] || live.verifyingModels[info.id];
  if (!info.is_downloaded && !running) models.startDownload(model);
  return true;
};

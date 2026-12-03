/** Where a download stands, in bytes. */
interface Downloading {
  kind: "downloading";
  downloaded: number;
  total: number;
}

/** The speech model: on disk, coming, or none selected and none coming. */
export type ModelPart = { kind: "ready" } | Downloading | { kind: "missing" };

/**
 * The read-aloud voice (Windows only; `none` elsewhere). `unknown` until the
 * backend has answered.
 */
export type VoicePart =
  | { kind: "ready" }
  | { kind: "none" }
  | { kind: "unknown" }
  | Downloading
  | { kind: "failed" };

export type HomeStatus =
  | { kind: "ready" }
  /** `percent` of both downloads together; null while a size is unknown. */
  | { kind: "preparing"; percent: number | null }
  | { kind: "problem"; problem: "noModel" | "voiceFailed" };

/**
 * Home's one status line. A problem that needs the user comes first, then
 * downloads as a single number, then Ready.
 */
export const homeStatus = (model: ModelPart, voice: VoicePart): HomeStatus => {
  if (model.kind === "missing") return { kind: "problem", problem: "noModel" };
  if (voice.kind === "failed")
    return { kind: "problem", problem: "voiceFailed" };

  const parts = [model, voice];
  if (parts.every((p) => p.kind === "ready" || p.kind === "none"))
    return { kind: "ready" };

  const downloads = parts.filter(
    (p): p is Downloading => p.kind === "downloading",
  );
  const total = downloads.reduce((sum, p) => sum + p.total, 0);
  const sized =
    voice.kind !== "unknown" &&
    downloads.length > 0 &&
    downloads.every((p) => p.total > 0);
  if (!sized) return { kind: "preparing", percent: null };
  const downloaded = downloads.reduce(
    (sum, p) => sum + Math.min(p.downloaded, p.total),
    0,
  );
  // Floor, so it reads 100 only once it's done (and then it's Ready).
  return {
    kind: "preparing",
    percent: Math.min(99, Math.floor((downloaded / total) * 100)),
  };
};

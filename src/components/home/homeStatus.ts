/** Where a download stands, in bytes. */
interface Downloading {
  kind: "downloading";
  downloaded: number;
  total: number;
}

/**
 * On disk. `bytes` is the size of a download that finished while Home
 * showed it, so the figure keeps counting it.
 */
interface Ready {
  kind: "ready";
  bytes?: number;
}

/** The speech model: on disk, coming, or none selected and none coming. */
export type ModelPart = Ready | Downloading | { kind: "missing" };

/**
 * The read-aloud voice (Windows only; `none` elsewhere). `unknown` until the
 * backend has answered.
 */
export type VoicePart =
  | Ready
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

  // A download that finished here counts as done, so the figure only grows.
  const downloads = parts.flatMap((p): Downloading[] =>
    p.kind === "downloading"
      ? [p]
      : p.kind === "ready" && p.bytes
        ? [{ kind: "downloading", downloaded: p.bytes, total: p.bytes }]
        : [],
  );
  const total = downloads.reduce((sum, p) => sum + p.total, 0);
  const sized =
    voice.kind !== "unknown" &&
    parts.some((p) => p.kind === "downloading") &&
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

/**
 * Whether each of Home's shortcut rows works yet: dictation once the model
 * is on disk, read aloud once the voice is (or when there is no voice, and
 * so no row). Rows that don't work yet are shown dimmed.
 */
export const shortcutsWork = (
  model: ModelPart,
  voice: VoicePart,
): { dictate: boolean; read: boolean } => ({
  dictate: model.kind === "ready",
  read: voice.kind === "ready" || voice.kind === "none",
});

/**
 * The try box's placeholder key: an invitation once dictation works (or
 * before the model list loads), a short wait while its model downloads, and
 * a pointer to the status line's setup when nothing is coming.
 */
export const tryPlaceholder = (model: ModelPart | null) =>
  !model || model.kind === "ready"
    ? "home.tryPlaceholder"
    : model.kind === "downloading"
      ? "home.tryWaiting"
      : "home.tryNeedsModel";

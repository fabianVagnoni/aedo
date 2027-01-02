import type { PillState } from "../../app/backend";
import type { TakeB } from "../../takes/types";

/** How long the pill takes to open (RecordingOverlay.css). */
const OPEN_MS = 460;

/** What Aedo's pill was showing, that long after the keys went down. */
export function dictationAt(take: TakeB, ms: number): PillState {
  const words = take.live.findLast((l) => l.atMs <= ms);
  const text = {
    committed: words?.committed ?? "",
    tentative: words?.tentative ?? "",
  };
  if (ms >= take.releaseMs) {
    return {
      mode: "working",
      kind: take.workingKind,
      ...text,
      sinceMs: ms,
    };
  }
  const firstWords = take.live[0]?.atMs ?? Infinity;
  return {
    mode: "live",
    ...text,
    bars: take.bars.findLast((b) => b.atMs <= ms)?.bars ?? Array(9).fill(0),
    elapsedS: Math.floor(ms / 1000),
    openness: Math.min(1, Math.max(0, (ms - firstWords) / OPEN_MS)),
    sinceMs: ms,
  };
}

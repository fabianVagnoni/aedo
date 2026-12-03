import assert from "node:assert/strict";
import { homeStatus } from "./homeStatus";

const ready = { kind: "ready" } as const;
const MB = 1024 * 1024;

// Everything on disk: ready.
assert.deepEqual(homeStatus(ready, ready), { kind: "ready" });
// Off Windows there's no voice to wait for.
assert.deepEqual(homeStatus(ready, { kind: "none" }), { kind: "ready" });

// One download: its own share.
assert.deepEqual(
  homeStatus(
    { kind: "downloading", downloaded: 160 * MB, total: 640 * MB },
    ready,
  ),
  { kind: "preparing", percent: 25 },
);

// Both downloading: one bar for both, weighted by size, never 100 early.
assert.deepEqual(
  homeStatus(
    { kind: "downloading", downloaded: 600 * MB, total: 640 * MB },
    { kind: "downloading", downloaded: 0, total: 360 * MB },
  ),
  { kind: "preparing", percent: 60 },
);
assert.deepEqual(
  homeStatus(
    { kind: "downloading", downloaded: 640 * MB - 1, total: 640 * MB },
    ready,
  ),
  { kind: "preparing", percent: 99 },
);

// A download that finished keeps its bytes in the figure, so the voice
// finishing first doesn't send it back down.
assert.deepEqual(
  homeStatus(
    { kind: "downloading", downloaded: 320 * MB, total: 640 * MB },
    { kind: "ready", bytes: 360 * MB },
  ),
  { kind: "preparing", percent: 68 },
);
assert.deepEqual(
  homeStatus(
    { kind: "ready", bytes: 640 * MB },
    { kind: "downloading", downloaded: 0, total: 360 * MB },
  ),
  { kind: "preparing", percent: 64 },
);
// Both done: ready, whatever they weighed.
assert.deepEqual(
  homeStatus({ kind: "ready", bytes: 640 * MB }, { kind: "ready", bytes: 1 }),
  { kind: "ready" },
);

// A download whose size isn't known yet: no number rather than a wrong one.
assert.deepEqual(
  homeStatus({ kind: "downloading", downloaded: 0, total: 0 }, ready),
  { kind: "preparing", percent: null },
);
// The voice's size is unknown until it starts: no number either.
assert.deepEqual(homeStatus(ready, { kind: "unknown" }), {
  kind: "preparing",
  percent: null,
});

// No speech model and none coming: dictation can't work, say so first.
assert.deepEqual(homeStatus({ kind: "missing" }, { kind: "failed" }), {
  kind: "problem",
  problem: "noModel",
});
// A stopped voice download needs a retry, even while the model downloads.
assert.deepEqual(
  homeStatus(
    { kind: "downloading", downloaded: 1, total: 2 },
    { kind: "failed" },
  ),
  { kind: "problem", problem: "voiceFailed" },
);

console.log("homeStatus: ok");

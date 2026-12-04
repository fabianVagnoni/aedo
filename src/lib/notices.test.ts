import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import { noticeDisplay } from "./notices";
import { BYTES_PER_MB, formatModelSize } from "./utils/format";

// Echoes the key and its options, so the test sees what would be shown.
const t = ((key: string, options?: Record<string, unknown>) =>
  options ? `${key} ${JSON.stringify(options)}` : key) as unknown as TFunction;

const downloading = noticeDisplay("CleanupDownloading");
assert.equal(downloading.detailInExplanation, true);

// The detail is the size in bytes, shown in the app's size format ("2.4 GB"
// in English; the separator follows the system locale).
const size = formatModelSize(2535376666 / BYTES_PER_MB);
assert.match(size, /^2[.,]4 GB$/);
assert.equal(
  downloading.explanation?.(t, "2535376666"),
  `errors.cleanupDownloading ${JSON.stringify({ size })}`,
);

// Without a usable size, the sentence leaves it out rather than show NaN.
for (const detail of [null, undefined, "", "abc", "0"]) {
  assert.equal(
    downloading.explanation?.(t, detail),
    "errors.cleanupDownloadingUnknownSize",
    String(detail),
  );
}

// Dictation on the CPU: the reason Rust sends stays visible as the detail.
const onCpu = noticeDisplay("DictationOnCpu");
assert.equal(onCpu.title, "errors.dictationOnCpuTitle");
assert.equal(
  onCpu.explanation?.(t, "no graphics card was found"),
  "errors.dictationOnCpu",
);
assert.ok(!onCpu.detailInExplanation);

console.log("notices tests passed");

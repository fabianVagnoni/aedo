import type { TFunction } from "i18next";
import { platform } from "@tauri-apps/plugin-os";
import type { NoticeCode } from "@/bindings";
import { BYTES_PER_MB, formatModelSize } from "@/lib/utils/format";

interface NoticeDisplay {
  title: string;
  // Without one, the Live overlay shows the notice's detail instead.
  explanation?: (t: TFunction, detail?: string | null) => string;
  // The explanation already says what the detail holds, so it isn't shown.
  detailInExplanation?: boolean;
}

// See "Error notices" in AGENTS.md for how to add a code.
const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed"),
  },
  PasteBlockedElevated: {
    title: "errors.pasteBlockedElevatedTitle",
    explanation: (t) => t("errors.pasteBlockedElevated"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) =>
      t(`errors.micPermissionDenied.${platform()}`, {
        defaultValue: t("errors.micPermissionDenied.generic"),
      }),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    explanation: (t) => t("errors.modelLoadFailed"),
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    explanation: (t) => t("errors.postProcessFailed"),
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    explanation: (t) => t("errors.filePostProcessFailed"),
  },
  CleanupDownloadFailed: {
    title: "errors.cleanupDownloadFailedTitle",
    explanation: (t) => t("errors.cleanupDownloadFailed"),
  },
  CleanupStartFailed: {
    title: "errors.cleanupStartFailedTitle",
    explanation: (t) => t("errors.cleanupStartFailed"),
  },
  CleanupSkipped: {
    title: "errors.cleanupSkippedTitle",
    explanation: (t) => t("errors.cleanupSkipped"),
  },
  // The detail is the download's size in bytes; without one the sentence
  // leaves the size out.
  CleanupDownloading: {
    title: "errors.cleanupDownloadingTitle",
    explanation: (t, detail) => {
      const bytes = Number(detail);
      return detail && bytes > 0
        ? t("errors.cleanupDownloading", {
            size: formatModelSize(bytes / BYTES_PER_MB),
          })
        : t("errors.cleanupDownloadingUnknownSize");
    },
    detailInExplanation: true,
  },
  ReadAloudStopped: {
    title: "errors.readAloudStoppedTitle",
    explanation: (t) => t("errors.readAloudStopped"),
  },
  ReadAloudOnCpu: {
    title: "errors.readAloudOnCpuTitle",
    explanation: (t) => t("errors.readAloudOnCpu"),
  },
  ReadAloudFailed: {
    title: "errors.readAloudFailedTitle",
    explanation: (t) => t("errors.readAloudFailed"),
  },
  ReadAloudNoOutput: {
    title: "errors.readAloudNoOutputTitle",
    explanation: (t) => t("errors.readAloudNoOutput"),
  },
  // The detail is the download's size in bytes, as for the cleanup model.
  VoiceDownloading: {
    title: "errors.voiceDownloadingTitle",
    explanation: (t, detail) => {
      const bytes = Number(detail);
      return detail && bytes > 0
        ? t("errors.voiceDownloading", {
            size: formatModelSize(bytes / BYTES_PER_MB),
          })
        : t("errors.voiceDownloadingUnknownSize");
    },
    detailInExplanation: true,
  },
  VoiceDownloadFailed: {
    title: "errors.voiceDownloadFailedTitle",
    explanation: (t) => t("errors.voiceDownloadFailed"),
  },
  ModelDownloading: {
    title: "errors.modelDownloadingTitle",
    explanation: (t) => t("errors.modelDownloading"),
  },
  // The detail is why the model is on the CPU, as Rust words it.
  DictationOnCpu: {
    title: "errors.dictationOnCpuTitle",
    explanation: (t) => t("errors.dictationOnCpu"),
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];

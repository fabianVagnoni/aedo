import { useEffect } from "react";
import { create } from "zustand";
import { commands, events, type VoiceAssetsProgress } from "@/bindings";

interface VoiceStore {
  progress: VoiceAssetsProgress | null;
  /** Events seen; a reply older than one is dropped, so it can't undo "ready". */
  seen: number;
  /** Home started the download once this session. */
  homeStarted: boolean;
}

const useVoiceStore = create<VoiceStore>(() => ({
  progress: null,
  seen: 0,
  homeStarted: false,
}));

// Followed for the app's life, so a page opened later knows where it stands.
let following = false;
const follow = () => {
  if (following) return;
  following = true;
  events.voiceAssetsProgress
    .listen(({ payload }) =>
      useVoiceStore.setState((s) => ({ progress: payload, seen: s.seen + 1 })),
    )
    .catch(console.error);
};

/**
 * Starts the download, or joins the one running, and records its state. A
 * call that fails reads as a failed download, so the page offers Try again
 * instead of waiting forever.
 */
const start = () => {
  const asked = useVoiceStore.getState().seen;
  const record = (now: VoiceAssetsProgress) => {
    if (useVoiceStore.getState().seen === asked)
      useVoiceStore.setState({ progress: now });
  };
  commands
    .startVoiceAssetsDownload()
    .then(record)
    .catch((e) => {
      console.error(e);
      record({ state: "failed", downloaded: 0, total: 0 });
    });
};

const READY: VoiceAssetsProgress = { state: "ready", downloaded: 0, total: 0 };

/**
 * The read-aloud voice download and a way to retry it. `start` says when to
 * start (or join) it: on every mount (`always`, Try read), or only the
 * first time this session (`once`, Home), after which only a retry does.
 * `preview` neither starts nor follows it and reports it ready.
 */
export const useVoiceDownload = (
  preview: boolean,
  { start: when = "always" }: { start?: "always" | "once" } = {},
) => {
  const progress = useVoiceStore((s) => s.progress);
  useEffect(() => {
    if (preview) return;
    follow();
    if (when === "once") {
      if (useVoiceStore.getState().homeStarted) return;
      useVoiceStore.setState({ homeStarted: true });
    }
    start();
  }, [preview, when]);
  return { progress: preview ? READY : progress, retry: start };
};

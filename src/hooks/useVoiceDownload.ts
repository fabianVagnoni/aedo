import { useEffect, useRef, useState } from "react";
import { commands, events, type VoiceAssetsProgress } from "@/bindings";

/**
 * The read-aloud voice download, started (or joined) on mount and followed
 * by its events. A reply older than an event is dropped, so it can't undo "ready".
 */
export const useVoiceDownload = (preview: boolean) => {
  const [progress, setProgress] = useState<VoiceAssetsProgress | null>(
    preview ? { state: "ready", downloaded: 0, total: 0 } : null,
  );
  const seen = useRef(0);
  const start = () => {
    if (preview) return;
    const asked = seen.current;
    commands
      .startVoiceAssetsDownload()
      .then((now) => seen.current === asked && setProgress(now))
      .catch(console.error);
  };
  useEffect(() => {
    if (preview) return;
    const off = events.voiceAssetsProgress.listen(({ payload }) => {
      seen.current++;
      setProgress(payload);
    });
    start();
    return () => {
      off.then((stop) => stop());
    };
  }, [preview]);
  return { progress, retry: start };
};

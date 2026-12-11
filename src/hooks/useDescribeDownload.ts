import { useEffect } from "react";
import { create } from "zustand";
import { commands, events, type DescribeAssetsProgress } from "@/bindings";

interface DescribeStore {
  progress: DescribeAssetsProgress | null;
  /** Events seen; a reply older than one is dropped, so it can't undo "ready". */
  seen: number;
  /** Whether the 38 MB server or the 27 MB ONNX Runtime is still to download (cleanup or read aloud hasn't fetched it). */
  serverMissing: boolean;
}

const useDescribeStore = create<DescribeStore>(() => ({
  progress: null,
  seen: 0,
  serverMissing: false,
}));

// Followed for the app's life, so a page opened later knows where it stands.
let following = false;
const follow = () => {
  if (following) return;
  following = true;
  events.describeAssetsProgress
    .listen(({ payload }) =>
      useDescribeStore.setState((s) => ({
        progress: payload,
        seen: s.seen + 1,
      })),
    )
    .catch(console.error);
};

/**
 * Asks where the download stands: with the setting on and files missing the
 * backend starts it (or joins the one running), with it off it only
 * reports. A call that fails reads as a failed download, so the page offers
 * Try again instead of waiting forever.
 */
const start = () => {
  const asked = useDescribeStore.getState().seen;
  const record = (now: DescribeAssetsProgress) => {
    if (useDescribeStore.getState().seen === asked)
      useDescribeStore.setState({ progress: now });
  };
  commands
    .startDescribeDownload()
    .then(record)
    .catch((e) => {
      console.error(e);
      record({ state: "failed", downloaded: 0, total: 0 });
    });
  commands
    .describeServerMissing()
    .then((serverMissing) => useDescribeStore.setState({ serverMissing }))
    .catch(console.error);
};

/** Deletes the two model files, then asks again, so the page sees them gone. */
const remove = () => {
  commands
    .removeDescribeModels()
    .then((result) => {
      if (result.status === "error") console.error(result.error);
    })
    .catch(console.error)
    .finally(start);
};

/**
 * The "Describe stickers and videos" download, and ways to retry and to
 * remove it. While `active` (the setting is offered here) it follows the
 * download and asks where it stands on mount and whenever the switch
 * changes, which starts the download when it turned on.
 */
export const useDescribeDownload = (active: boolean, enabled: boolean) => {
  const progress = useDescribeStore((s) => s.progress);
  const serverMissing = useDescribeStore((s) => s.serverMissing);
  useEffect(() => {
    if (!active) return;
    follow();
    start();
  }, [active, enabled]);
  return { progress, serverMissing, retry: start, remove };
};

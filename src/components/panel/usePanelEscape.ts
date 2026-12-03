import { useEffect } from "react";
import { commands } from "@/bindings";
import { shortcutCaptureRunning } from "@/hooks/useShortcutCapture";
import { useNoticeStore } from "@/stores/noticeStore";

/**
 * Esc hides the tray panel, as clicking away does. Not when something in the
 * panel used it first (a menu, a dialog, the notices list) or while a
 * shortcut is being recorded, where Esc can be the key being recorded.
 */
export const usePanelEscape = () => {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (event.repeat || shortcutCaptureRunning()) return;
      if (useNoticeStore.getState().panelOpen) return;
      commands.hidePanel().catch(console.error);
    };
    // Bubbling, after the panel's own handlers had their turn.
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
};

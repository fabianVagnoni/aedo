import { useEffect } from "react";
import { commands } from "@/bindings";
import { shortcutCaptureRunning } from "@/hooks/useShortcutCapture";

/**
 * Esc hides the tray panel, as clicking away does. Not when something in the
 * panel used it first (a menu, a dialog, the notices list: each calls
 * `preventDefault`) or while a shortcut is being recorded, where Esc can be
 * the key being recorded. The backend also keeps the panel while Esc is
 * cancelling a dictation or a read, and when the window isn't a panel.
 */
export const usePanelEscape = () => {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      if (event.repeat || shortcutCaptureRunning()) return;
      commands.hidePanel().catch(console.error);
    };
    // Bubbling, after the panel's own handlers had their turn.
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
};

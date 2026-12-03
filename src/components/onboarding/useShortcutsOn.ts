import { useEffect } from "react";
import { commands } from "@/bindings";

/**
 * Turns on the global shortcuts (and the input they type with) on the screens
 * that use them: until then both are inert. Idempotent, so every such screen
 * calls it, whichever one a relaunch resumes on; Permissions does it too, and
 * finishing onboarding does it last.
 */
export const useShortcutsOn = (preview: boolean) => {
  useEffect(() => {
    if (preview) return;
    Promise.all([
      commands.initializeEnigo(),
      commands.initializeShortcuts(),
    ]).catch(console.error);
  }, [preview]);
};

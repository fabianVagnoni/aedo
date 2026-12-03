import type { OSType } from "@/lib/utils/keyboard";

/**
 * The tip on onboarding's close button: where the app goes. With a tray
 * icon the window hides to it (named as each system names it); without
 * one it is minimized to the taskbar. `null` until the app has said which:
 * a tip that is true either way.
 */
export const closeHintKey = (os: OSType, tray: boolean | null): string =>
  tray === null
    ? "onboarding.shell.closeHintUnknown"
    : !tray
      ? "onboarding.shell.closeHintNoTray"
      : os === "macos"
        ? "onboarding.shell.closeHintMac"
        : os === "linux"
          ? "onboarding.shell.closeHintLinux"
          : "onboarding.shell.closeHint";

/**
 * Welcome's title: it promises read aloud only where it can be used (Windows,
 * with its shortcut bound).
 */
export const welcomeTitleKey = (readAloud: boolean) =>
  readAloud ? "onboarding.welcome.title" : "onboarding.welcome.titleDictation";

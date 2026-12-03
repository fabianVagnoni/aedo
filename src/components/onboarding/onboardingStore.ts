import { create } from "zustand";
import {
  CHINESE_SCRIPTS,
  suggestedLanguages,
  suggestedScript,
  type ChineseScriptChoice,
} from "@/lib/utils/languageSuggestions";

export type OnboardingStep =
  | "welcome"
  | "permissions"
  | "try"
  | "read"
  | "done";

export const STEP_ORDER: OnboardingStep[] = [
  "welcome",
  "permissions",
  "try",
  "read",
  "done",
];

/**
 * The screens this run shows: Permissions only when the system needs one
 * (checked once, at the start), Try read only where read aloud works.
 */
export const visibleSteps = (
  permissions: boolean,
  readAloud: boolean,
): OnboardingStep[] =>
  STEP_ORDER.filter(
    (s) => (s !== "permissions" || permissions) && (s !== "read" || readAloud),
  );

/**
 * The screen to show for `step` (the first, if this run doesn't show it)
 * and its dash: same count on every screen, a different one lit on each.
 */
export const stepProgress = (steps: OnboardingStep[], step: OnboardingStep) => {
  const shown = steps.includes(step) ? step : steps[0];
  return { step: shown, index: steps.indexOf(shown), count: steps.length };
};

/**
 * A saved step, or null if it isn't one. First run's old Model and Demo
 * screens are gone: someone who quit there comes back to Try it.
 */
export const restoredStep = (v: unknown): OnboardingStep | null =>
  v === "model" || v === "demo"
    ? "try"
    : STEP_ORDER.includes(v as OnboardingStep)
      ? (v as OnboardingStep)
      : null;

/** What the flow remembers between screens, and across a relaunch. */
interface Persisted {
  step: OnboardingStep;
  /** Spoken languages (codes), in the order they were picked. */
  languages: string[];
  script: ChineseScriptChoice;
  /** The selected model (catalog id); null means the recommendation. */
  modelId: string | null;
  /** A model picked from the full list: it stays on Model as a fourth row. */
  extraModelId: string | null;
  /** The model being downloaded, or already on disk (catalog id). */
  downloadId: string | null;
  /** Back after the Accessibility relaunch: Permissions says so. */
  welcomeBack: boolean;
  /** Which ways of using the shortcut they've done for real (Try it). */
  lessons: { hold: boolean; tap: boolean };
  /** What they dictated into Try it's note; Try read reads it back. */
  note: string;
  /** Set when All set's panel jumps back to a screen; continuing returns here. */
  returnTo: OnboardingStep | null;
  /** Start Handy at login: set on All set, saved when they finish. */
  atLogin: boolean;
}

interface OnboardingState extends Persisted {
  /** Debug preview: no permission prompts, downloads or setting writes. */
  preview: boolean;
  /** The download of `downloadId` stopped (failed, or cut off by a quit). */
  downloadFailed: boolean;

  set: (patch: Partial<Persisted & { downloadFailed: boolean }>) => void;
  setLessons: (patch: Partial<{ hold: boolean; tap: boolean }>) => void;
  /** Start over (a new person, or a preview). */
  reset: (preview: boolean) => void;
}

const STORAGE_KEY = "handy.onboarding";

const fresh = (): Persisted => ({
  step: "welcome",
  languages: suggestedLanguages(),
  script: suggestedScript(),
  modelId: null,
  extraModelId: null,
  downloadId: null,
  welcomeBack: false,
  lessons: { hold: false, tap: false },
  note: "",
  returnTo: null,
  atLogin: true,
});

const isStringList = (v: unknown): v is string[] =>
  Array.isArray(v) && v.every((x) => typeof x === "string");

/** Saved progress, field by field: anything malformed starts fresh. */
const load = (): Persisted => {
  const base = fresh();
  try {
    const saved: unknown = JSON.parse(
      localStorage.getItem(STORAGE_KEY) ?? "null",
    );
    if (!saved || typeof saved !== "object") return base;
    const fields = saved as Record<string, unknown>;
    const pick = <K extends keyof Persisted>(
      key: K,
      ok: (v: unknown) => boolean,
    ): Persisted[K] =>
      ok(fields[key]) ? (fields[key] as Persisted[K]) : base[key];
    const isId = (v: unknown) => v === null || typeof v === "string";
    const isBool = (v: unknown) => typeof v === "boolean";
    return {
      step: restoredStep(fields.step) ?? base.step,
      languages: pick("languages", isStringList),
      script: pick("script", (v) => CHINESE_SCRIPTS.some((c) => c.id === v)),
      modelId: pick("modelId", isId),
      extraModelId: pick("extraModelId", isId),
      downloadId: pick("downloadId", isId),
      welcomeBack: pick("welcomeBack", isBool),
      // A detour back to a screen that's gone just ends.
      returnTo: STEP_ORDER.includes(fields.returnTo as OnboardingStep)
        ? (fields.returnTo as OnboardingStep)
        : null,
      atLogin: pick("atLogin", isBool),
      note: pick("note", (v) => typeof v === "string"),
      lessons: pick(
        "lessons",
        (v) =>
          !!v &&
          typeof v === "object" &&
          isBool((v as Persisted["lessons"]).hold) &&
          isBool((v as Persisted["lessons"]).tap),
      ),
    };
  } catch {
    return base;
  }
};

const save = (state: OnboardingState) => {
  if (state.preview) return;
  const persisted: Persisted = {
    step: state.step,
    languages: state.languages,
    script: state.script,
    modelId: state.modelId,
    extraModelId: state.extraModelId,
    downloadId: state.downloadId,
    welcomeBack: state.welcomeBack,
    lessons: state.lessons,
    note: state.note,
    returnTo: state.returnTo,
    atLogin: state.atLogin,
  };
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(persisted));
  } catch {
    // localStorage unavailable: a relaunch starts over, nothing worse
  }
};

/** Forget the flow (it's done, or starting over), saved and in memory. */
export const clearOnboardingProgress = () => {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // ignore
  }
  useOnboardingStore.getState().reset(false);
};

export const useOnboardingStore = create<OnboardingState>()((set, get) => ({
  ...load(),
  preview: false,
  downloadFailed: false,

  set: (patch) => {
    set(patch);
    save(get());
  },
  setLessons: (patch) => {
    set({ lessons: { ...get().lessons, ...patch } });
    save(get());
  },
  reset: (preview) => {
    set({ ...(preview ? fresh() : load()), preview, downloadFailed: false });
  },
}));

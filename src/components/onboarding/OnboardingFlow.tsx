import React, { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ChineseScript } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import {
  stepProgress,
  visibleSteps,
  clearOnboardingProgress,
  useOnboardingStore,
  type OnboardingStep,
} from "./onboardingStore";
import { usePermissions } from "./usePermissions";
import type { ChineseScriptChoice } from "@/lib/utils/languageSuggestions";
import { isChinese } from "@/lib/utils/languageSuggestions";
import { Welcome } from "./screens/Welcome";
import { Permissions } from "./screens/Permissions";
import { TryIt } from "./screens/TryIt";
import { TryRead } from "./screens/TryRead";
import { useOsType } from "@/hooks/useOsType";
import { DownloadStatus } from "./DownloadStatus";
import { useOnboardingModels } from "./useOnboardingModels";
import { useModelStore } from "@/stores/modelStore";
import { downloadPick } from "./downloadPick";
import { autoPick, firstRunModel } from "./autoPick";
import { modelMatchesLanguage } from "@handy-computer/models";
import { TextLink } from "../ui/TextLink";

interface OnboardingFlowProps {
  /** Debug preview: inert (no prompts, downloads or setting writes). */
  preview?: boolean;
  /** The screen a preview opens on. */
  previewStep?: OnboardingStep;
  /** Called after the last screen, to show Settings. */
  onComplete: () => void;
}

// The backend's chinese_script values for the script picked on Welcome.
const SCRIPT_SETTING: Record<ChineseScriptChoice, ChineseScript> = {
  "zh-Hans": "simplified",
  "zh-Hant": "traditional_tw",
  "zh-HK": "traditional_hk",
};

/** First-run onboarding. Progress persists, so a relaunch or quit resumes. */
export const OnboardingFlow: React.FC<OnboardingFlowProps> = ({
  preview = false,
  previewStep,
  onComplete,
}) => {
  const { t, i18n } = useTranslation();
  const store = useOnboardingStore();
  const { settings, updateSetting } = useSettings();
  const permissions = usePermissions(preview);
  const osType = useOsType();
  const models = useOnboardingModels(store.languages);
  const currentModel = useModelStore((s) => s.currentModel);
  const selectModel = useModelStore((s) => s.selectModel);

  // Before the effects that use it, and before any early return.
  const startModel = (id: string) => {
    if (!preview) downloadPick(models, id, store.downloadId);
    store.set({
      modelId: id,
      downloadId: id,
    });
  };

  // Once models and settings load, from the first screen: resume a download
  // a quit cut off, else keep a selected model that's on disk, else download
  // the auto-picked one. Reads the store since reset() runs first.
  const settingsLoaded = !!settings;
  useEffect(() => {
    if (preview || !models.offered.length || !settings) return;
    const { downloadId, languages } = useOnboardingStore.getState();
    const current = models.offered.find((m) => m.id === downloadId);
    const selected = models.catalogFor(settings.selected_model ?? "");
    const next = firstRunModel(
      downloadId,
      current && models.downloadState(current).state,
      selected && models.infoFor(selected)?.is_downloaded
        ? selected.id
        : undefined,
      () => autoPick(models, languages),
    );
    if (next && "keep" in next) store.set({ downloadId: next.keep });
    else if (next) startModel(next.start);
    // Decided once the model list and settings are in.
  }, [models.offered.length, settingsLoaded]);

  // The read-aloud voice downloads from the first screen too (it may already
  // be, since app start); its screen shows the progress.
  useEffect(() => {
    if (preview || osType !== "windows") return;
    commands.startVoiceAssetsDownload().catch(console.error);
  }, [preview, osType]);

  /** Welcome's languages may need another model than the one downloading. */
  const repick = () => {
    if (preview) return;
    const { downloadId, languages } = useOnboardingStore.getState();
    const current = models.offered.find((m) => m.id === downloadId);
    if (current && languages.every((l) => modelMatchesLanguage(current, l)))
      return;
    const id = autoPick(models, languages);
    if (id) startModel(id);
  };

  // Select the picked model as soon as it's on disk, so Try it can use it.
  const downloaded = models.offered.find((m) => m.id === store.downloadId);
  const downloadedInfo = downloaded && models.infoFor(downloaded);
  useEffect(() => {
    if (preview || !downloadedInfo?.is_downloaded) return;
    if (currentModel !== downloadedInfo.id) selectModel(downloadedInfo.id);
  }, [
    preview,
    downloadedInfo?.id,
    downloadedInfo?.is_downloaded,
    currentModel,
    selectModel,
  ]);

  // Try it teaches hold and tap, which only hold_or_toggle supports;
  // settings migrated from push_to_talk may still be Toggle or PushToTalk.
  const activationSet = useRef(false);
  const activation = settings?.shortcut_activation;
  useEffect(() => {
    if (preview || !activation || activationSet.current) return;
    activationSet.current = true;
    if (activation !== "hold_or_toggle")
      updateSetting("shortcut_activation", "hold_or_toggle");
  }, [preview, activation]);

  // Before first paint so a preview never shows the saved step.
  useLayoutEffect(() => {
    store.reset(preview);
    if (preview && previewStep) store.set({ step: previewStep });
    return () => {
      if (preview) store.reset(false);
    };
    // Once per mount.
  }, []);

  // Restore the UI language a preview may have changed on Welcome.
  useEffect(() => {
    if (!preview) return;
    const before = i18n.language;
    return () => {
      if (i18n.language !== before) i18n.changeLanguage(before);
    };
  }, [preview]);

  // Settings too: whether Try read is a step depends on them.
  if (!permissions.checked || !settings) return null;

  // Read aloud is Windows only, and needs its shortcut.
  const readAloud =
    preview ||
    (osType === "windows" && !!settings?.bindings?.read_aloud?.current_binding);
  const steps = visibleSteps(
    permissions.needed || store.welcomeBack,
    readAloud,
  );
  const { step, ...progress } = stepProgress(steps, store.step);
  // Reaching returnTo ends the detour.
  const go = (to: OnboardingStep) => {
    store.set(
      to === store.returnTo ? { step: to, returnTo: null } : { step: to },
    );
  };
  /** Next screen, or back to All set after a detour from its panel. */
  const onward = () => (store.returnTo ? go(store.returnTo) : next());
  const next = () => {
    const i = steps.indexOf(step);
    if (i < steps.length - 1) go(steps[i + 1]);
    else finish();
  };

  const back = () => {
    const i = steps.indexOf(step);
    if (i > 0) go(steps[i - 1]);
  };

  const finish = async () => {
    // Saved only now: each login item change posts a macOS notification.
    if (!preview) {
      await updateSetting("autostart_enabled", store.atLogin);
      await commands.completeOnboarding();
    }
    onComplete();
    // After Settings replaces the flow, so Welcome doesn't flash.
    if (!preview) clearOnboardingProgress();
  };

  const downloadNow = preview
    ? ({ state: "ready" } as const)
    : models.downloadState(downloaded);
  const modelReady = downloadNow.state === "ready";

  const saveLanguages = () => {
    if (preview) return;
    const { languages, script } = useOnboardingStore.getState();
    // The model's own Language stays as is; effective_language uses these.
    updateSetting("spoken_languages", languages);
    if (languages.some(isChinese))
      updateSetting("chinese_script", SCRIPT_SETTING[script]);
  };

  switch (step) {
    case "welcome":
      return (
        <Welcome
          progress={progress}
          readAloud={readAloud}
          onContinue={() => {
            saveLanguages();
            repick();
            onward();
          }}
        />
      );
    case "permissions":
      return (
        <Permissions
          permissions={permissions}
          progress={progress}
          onBack={back}
          onContinue={next}
        />
      );
    case "read":
      return (
        <TryRead
          progress={progress}
          os={osType}
          onBack={back}
          onContinue={next}
        />
      );
    // A mount each: Try read comes between them.
    case "try":
    case "done":
      return (
        <TryIt
          key={step}
          progress={progress}
          os={osType}
          finished={step === "done"}
          ready={modelReady}
          // A known download still to finish: Try it's card waits for it.
          waiting={
            !downloaded || modelReady
              ? null
              : downloadNow.state === "failed"
                ? "failed"
                : "downloading"
          }
          download={
            <div className="flex min-w-0 items-center gap-[12px]">
              <DownloadStatus models={models} model={downloaded} plain />
              {downloadNow.state === "failed" && downloaded && (
                <TextLink
                  className="shrink-0 whitespace-nowrap"
                  onClick={() => startModel(downloaded.id)}
                >
                  {t("onboarding.download.retryDownload")}
                </TextLink>
              )}
            </div>
          }
          onEdit={(to) => store.set({ step: to, returnTo: "done" })}
          onBack={back}
          onNext={next}
          onDone={finish}
        />
      );
  }
};

import React, { useEffect, useRef } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Settings } from "lucide-react";
import { commands } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { useVoiceDownload } from "@/hooks/useVoiceDownload";
import { useModelStore } from "@/stores/modelStore";
import { formatModelSize } from "@/lib/utils/format";
import { Keycaps } from "../shared/Keycaps";
import { Button } from "../ui/Button";
import { useOnboardingModels } from "../onboarding/useOnboardingModels";
import { autoPick } from "../onboarding/autoPick";
import { LocalVoiceWordmark } from "../icons/LocalVoiceMark";
import { PanelPage } from "../panel/PanelPage";
import {
  homeStatus,
  shortcutsWork,
  type HomeStatus,
  type ModelPart,
  type VoicePart,
} from "./homeStatus";

interface HomeProps {
  onSettings: () => void;
  /** Where a speech model is chosen when there's none to download. */
  onModels: () => void;
  /** The page's foot, left out while a problem shows. */
  footer: React.ReactNode;
}

/**
 * The speech model first run would download for these languages, and a way
 * to start it: on disk, it becomes the selected model.
 */
const useModelDownload = (languages: string[]) => {
  const models = useOnboardingModels(languages);
  const id = autoPick(models, languages);
  const model = models.offered.find((m) => m.id === id);
  const info = model && models.infoFor(model);
  const start = () => {
    if (!info) return;
    const store = useModelStore.getState();
    store.downloadModel(info.id).then((ok) => {
      if (ok && !useModelStore.getState().currentModel)
        useModelStore.getState().selectModel(info.id);
    });
  };
  return info ? { sizeMb: info.size_mb, start } : null;
};

/**
 * Remembers the size of each download Home saw running, so once one
 * finishes the status keeps counting its bytes (`homeStatus`).
 */
const useSteady = () => {
  const sizes = useRef<Record<string, number>>({});
  return <P extends ModelPart | VoicePart>(name: string, part: P): P => {
    if (part.kind === "downloading" && part.total > 0)
      sizes.current[name] = part.total;
    if (part.kind === "ready" && sizes.current[name])
      return { ...part, bytes: sizes.current[name] };
    return part;
  };
};

/** The speech model in use, from the model list. */
const useModelPart = (): ModelPart | null => {
  const {
    initialized,
    models,
    currentModel,
    downloadingModels,
    downloadProgress,
  } = useModelStore();
  if (!initialized) return null;
  if (models.find((m) => m.id === currentModel)?.is_downloaded)
    return { kind: "ready" };
  // A download that hasn't reported yet counts, at an unknown size.
  const downloads = Object.keys(downloadingModels).map(
    (id) => downloadProgress[id] ?? { downloaded: 0, total: 0 },
  );
  if (downloads.length === 0) return { kind: "missing" };
  return {
    kind: "downloading",
    downloaded: downloads.reduce((sum, p) => sum + p.downloaded, 0),
    total: downloads.reduce((sum, p) => sum + p.total, 0),
  };
};

/**
 * The panel's landing page: whether dictation is ready, the two shortcuts,
 * and a box to try them in.
 */
export const Home: React.FC<HomeProps> = ({ onSettings, onModels, footer }) => {
  const { t } = useTranslation();
  const os = useOsType();
  const { getSetting } = useSettings();
  const bindings = getSetting("bindings");
  const dictateKeys = bindings?.transcribe?.current_binding ?? "";
  const readKeys =
    os === "windows" ? (bindings?.read_aloud?.current_binding ?? "") : "";

  // Started once this session; after that only "Try again" retries it.
  const voice = useVoiceDownload(!readKeys, { start: "once" });
  const steady = useSteady();
  const model = useModelPart();
  // No shortcut, or the backend says read aloud can't be used: no voice.
  const p = voice.progress;
  const voicePart: VoicePart =
    !readKeys || p?.state === "unneeded"
      ? { kind: "none" }
      : !p
        ? { kind: "unknown" }
        : p.state === "downloading"
          ? { kind: "downloading", downloaded: p.downloaded, total: p.total }
          : { kind: p.state };
  const modelNow = model && steady("model", model);
  const voiceNow = steady("voice", voicePart);
  const status = modelNow && homeStatus(modelNow, voiceNow);
  // Rows that can't work yet are dimmed, so Home doesn't invite a try early
  // (not before the model list loads, which would only flash).
  const works = modelNow
    ? shortcutsWork(modelNow, voiceNow)
    : { dictate: true, read: true };
  const waiting = "opacity-50 transition-opacity";
  const download = useModelDownload(getSetting("spoken_languages") ?? []);

  // The box reports its selection, so read aloud can read from this window.
  const box = useRef<HTMLTextAreaElement>(null);
  const report = () => {
    const el = box.current;
    const text =
      el && document.activeElement === el
        ? el.value.slice(el.selectionStart, el.selectionEnd)
        : "";
    commands.setOwnSelection(text.trim() ? text : null).catch(console.error);
  };
  useEffect(
    () => () => {
      commands.setOwnSelection(null).catch(console.error);
    },
    [],
  );

  const keycaps = (binding: string) => (
    <Keycaps binding={binding} osType={os} size="line" className="mx-[3px]" />
  );

  return (
    <PanelPage
      title={<LocalVoiceWordmark />}
      action={
        <button
          type="button"
          onClick={onSettings}
          aria-label={t("home.settings")}
          title={t("home.settings")}
          className="grid size-[34px] cursor-pointer place-items-center rounded-lg text-ink-2 hover:bg-wash hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
        >
          <Settings size={19} />
        </button>
      }
      footer={status?.kind === "problem" ? null : footer}
      fill
    >
      <div className="px-[4px] pt-[2px]">
        {status && (
          <StatusLine
            status={status}
            download={download}
            onModels={onModels}
            onRetry={voice.retry}
          />
        )}
      </div>
      <div className="flex flex-col divide-y divide-line rounded-lg border border-line">
        <p
          className={`m-0 px-[14px] py-[12px] text-[15px] leading-[30px] ${works.dictate ? "" : waiting}`}
        >
          <Trans
            i18nKey="home.hold"
            components={{ keys: keycaps(dictateKeys) }}
          />
        </p>
        {readKeys && (
          <div className={`px-[14px] py-[8px] ${works.read ? "" : waiting}`}>
            <p className="m-0 pt-[4px] text-[15px] leading-[30px]">
              <Trans
                i18nKey="home.tap"
                components={{ keys: keycaps(readKeys) }}
              />
            </p>
            <p className="m-0 text-xs text-ink-3">{t("home.tapSub")}</p>
          </div>
        )}
      </div>
      <label className="flex min-h-[110px] flex-1 flex-col gap-[6px]">
        <span className="px-[4px] text-xs font-medium text-ink-3 uppercase tracking-wide">
          {t("home.tryLabel")}
        </span>
        <textarea
          ref={box}
          placeholder={t(
            works.dictate ? "home.tryPlaceholder" : "home.tryWaiting",
          )}
          spellCheck={false}
          onSelect={report}
          onKeyUp={report}
          onMouseUp={report}
          onFocus={report}
          onBlur={report}
          onInput={report}
          className="min-h-0 w-full flex-1 resize-none select-text rounded-lg border-[1.5px] border-line-strong bg-background px-[12px] py-[10px] text-[15px] leading-[1.5] text-text placeholder:text-ink-3 focus:border-plum-pick focus:outline-none"
        />
      </label>
    </PanelPage>
  );
};

/** Ready, getting ready (with how far), or what's wrong and its one fix. */
const StatusLine: React.FC<{
  status: HomeStatus;
  download: ReturnType<typeof useModelDownload>;
  onModels: () => void;
  onRetry: () => void;
}> = ({ status, download, onModels, onRetry }) => {
  const { t } = useTranslation();
  if (status.kind === "ready")
    return (
      <p role="status" className="m-0 flex items-center gap-[8px] text-[15px]">
        <span className="size-[8px] rounded-full bg-moss" aria-hidden="true" />
        <span className="font-semibold">{t("home.ready")}</span>
        <span className="text-ink-3">{t("home.readySub")}</span>
      </p>
    );
  if (status.kind === "preparing")
    return (
      <div role="status" className="flex flex-col gap-[8px]">
        <p className="m-0 flex items-center justify-between gap-[8px] text-[15px]">
          <span className="font-semibold">{t("home.preparing")}</span>
          {status.percent !== null && (
            <span className="text-sm tabular-nums text-ink-2">
              {t("home.percent", { percent: status.percent })}
            </span>
          )}
        </p>
        <div className="h-[4px] overflow-hidden rounded-full bg-wash">
          <div
            className={`h-full rounded-full bg-logo-primary transition-[width] duration-300 ${status.percent === null ? "w-1/4 animate-pulse" : ""}`}
            style={
              status.percent === null
                ? undefined
                : { width: `${Math.max(status.percent, 2)}%` }
            }
          />
        </div>
        <p className="m-0 text-xs text-ink-3">{t("home.preparingSub")}</p>
      </div>
    );
  const noModel = status.problem === "noModel";
  // One primary button that fixes it: download the model first run would,
  // retry the voice, or (with nothing to offer) choose a model.
  const action = !noModel
    ? { label: t("home.retry"), run: onRetry }
    : download
      ? {
          label: t("home.download", {
            size: formatModelSize(download.sizeMb),
          }),
          run: download.start,
        }
      : { label: t("home.chooseModel"), run: onModels };
  return (
    <div role="status" className="flex flex-col items-start gap-[10px]">
      <div>
        <p className="m-0 flex items-center gap-[8px] text-[15px] text-warning">
          <span
            aria-hidden="true"
            className="grid size-[16px] shrink-0 place-items-center rounded-full bg-warning text-[11px] font-bold leading-none text-background"
          >
            !
          </span>
          <span className="font-semibold">
            {t(noModel ? "home.noModel" : "home.voiceFailed")}
          </span>
        </p>
        <p className="m-0 ps-[24px] text-sm text-ink-2">
          {t(noModel ? "home.noModelSub" : "home.voiceFailedSub")}
        </p>
      </div>
      <Button
        variant="primary"
        size="md"
        className="ms-[24px]"
        onClick={action.run}
      >
        {action.label}
      </Button>
    </div>
  );
};

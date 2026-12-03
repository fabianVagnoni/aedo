import React, { useEffect, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { commands, events, type VoiceAssetsProgress } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import type { OSType } from "@/lib/utils/keyboard";
import { BYTES_PER_MB, formatModelSize } from "@/lib/utils/format";
import { Button } from "../../ui/Button";
import { TextLink } from "../../ui/TextLink";
import { Keycaps } from "../../shared/Keycaps";
import { DoneMark } from "../../shared/DoneMark";
import { ProgressRing } from "../../shared/ProgressRing";
import { OnboardingShell, ScreenHeader, ScreenMain } from "../OnboardingShell";
import { useOnboardingStore } from "../onboardingStore";
import { useShortcutsOn } from "../useShortcutsOn";
import { sentenceToRead } from "../readSentence";

/**
 * The voice download that Welcome started (or joined), followed by its
 * events. A reply older than an event is dropped, so it can't undo "ready".
 */
const useVoiceDownload = (preview: boolean) => {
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

interface TryReadProps {
  progress: { index: number; count: number };
  os: OSType;
  onBack: () => void;
  onContinue: () => void;
}

/**
 * Read aloud, tried for real: what they dictated on Try it, selected in a
 * box; the read-aloud shortcut reads it. The box reports its selection to
 * the backend, so a read from our own window never sends Ctrl+C to itself.
 */
export const TryRead: React.FC<TryReadProps> = ({
  progress,
  os,
  onBack,
  onContinue,
}) => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const { preview, note } = useOnboardingStore();
  const keys = getSetting("bindings")?.read_aloud?.current_binding ?? "";
  const voice = useVoiceDownload(preview);
  const [heard, setHeard] = useState(false);
  const [selected, setSelected] = useState(true);
  const box = useRef<HTMLTextAreaElement>(null);
  const [sentence] = useState(() =>
    sentenceToRead(note, t("onboarding.read.sample")),
  );

  useShortcutsOn(preview);

  useEffect(() => {
    if (preview) return;
    const off = events.readAloudStarted.listen(() => setHeard(true));
    return () => {
      off.then((stop) => stop());
    };
  }, [preview]);

  /** Tell the backend what's selected in the box, if it has focus. */
  const report = () => {
    const el = box.current;
    const focused = !!el && document.activeElement === el;
    const text = focused
      ? el.value.slice(el.selectionStart, el.selectionEnd)
      : "";
    setSelected(!!text.trim());
    if (!preview)
      commands.setOwnSelection(text.trim() ? text : null).catch(console.error);
  };

  // Arrive with the sentence selected, so the shortcut has it at once.
  useEffect(() => {
    const el = box.current;
    el?.focus({ preventScroll: true });
    el?.select();
    report();
    return () => {
      if (!preview) commands.setOwnSelection(null).catch(console.error);
    };
  }, []);

  const keycaps = (
    <Keycaps binding={keys} osType={os} size="line" className="mx-[2px]" />
  );
  const ready = voice.progress?.state === "ready";

  let status: React.ReactNode = null;
  if (heard) {
    status = (
      <>
        <DoneMark />
        <span className="text-moss">
          <Trans
            i18nKey="onboarding.read.heard"
            components={{ keys: keycaps }}
          />
        </span>
      </>
    );
  } else if (voice.progress?.state === "failed") {
    status = (
      <>
        <span
          aria-hidden="true"
          className="grid size-[16px] shrink-0 place-items-center rounded-full bg-warning text-[11px] font-bold leading-none text-background"
        >
          !
        </span>
        <span className="text-warning">{t("onboarding.read.failed")}</span>
        <TextLink onClick={voice.retry}>{t("onboarding.read.retry")}</TextLink>
      </>
    );
  } else if (voice.progress && !ready) {
    const { downloaded, total } = voice.progress;
    const size = (bytes: number) =>
      formatModelSize(Math.max(bytes, 1) / BYTES_PER_MB);
    status = (
      <>
        <ProgressRing value={total ? downloaded / total : 0} size={20} />
        <span className="min-w-0 leading-[1.35]">
          <span className="block font-medium text-text">
            {t("onboarding.read.downloading")}
          </span>
          {total > 0 && (
            <span className="block text-label tabular-nums text-ink-3">
              {t("onboarding.download.progress", {
                done: size(downloaded),
                total: size(total),
              })}
            </span>
          )}
        </span>
      </>
    );
  }

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      primary={
        heard ? (
          <Button variant="primary" size="lg" onClick={onContinue}>
            {t("onboarding.shell.continue")}
          </Button>
        ) : (
          <Button variant="outline" size="lg" onClick={onContinue}>
            {t("onboarding.try.skip")}
          </Button>
        )
      }
    >
      <ScreenMain
        header={
          <ScreenHeader
            title={t("onboarding.read.title")}
            sub={
              <Trans
                i18nKey={
                  selected
                    ? "onboarding.read.selected"
                    : "onboarding.read.select"
                }
                components={{ keys: keycaps }}
              />
            }
          />
        }
      >
        <div className="flex w-full max-w-[340px] flex-col gap-[14px]">
          <textarea
            ref={box}
            defaultValue={sentence}
            aria-label={t("onboarding.read.textLabel")}
            spellCheck={false}
            onSelect={report}
            onKeyUp={report}
            onMouseUp={report}
            onFocus={report}
            onBlur={report}
            onInput={report}
            className="h-[112px] w-full resize-none select-text rounded-panel border-[1.5px] border-line-strong bg-background p-[12px] text-body leading-[1.5] text-text focus:border-plum-pick focus:outline-none"
          />
          <div
            role="status"
            className="flex min-h-[40px] items-center justify-center gap-[10px] text-small"
          >
            {status}
          </div>
        </div>
      </ScreenMain>
    </OnboardingShell>
  );
};

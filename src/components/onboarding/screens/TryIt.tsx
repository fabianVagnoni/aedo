import React, { useEffect, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import {
  keycapLabel,
  type OSType,
  spaceDoesNotClick,
} from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { TextLink } from "../../ui/TextLink";
import { CapturedKeys, captureHintKey, Keycaps } from "../../shared/Keycaps";
import { OnboardingShell, ScreenSub, ScreenTitle } from "../OnboardingShell";
import { LinuxGuide } from "../LinuxGuide";
import { TrayPanel } from "../TrayPanel";
import { useOnboardingStore } from "../onboardingStore";
import { useTryEngine } from "../useTryEngine";
import { MicrophoneDropdown } from "../../settings/MicrophoneSelector";
import { useSettings } from "@/hooks/useSettings";
import "./tryit.css";

/** The coach's line. A new `id` fades in; the same `id` stays mounted. */
type Say =
  | { shape: "instruction"; id: string; line: React.ReactNode }
  | {
      shape: "outcome" | "problem" | "waiting";
      id: string;
      /** None when the sub says it all (a stopped download and its Retry). */
      line: string | null;
      sub: React.ReactNode;
    };

/** The shortcut's keys in a line; when idle, click to record new ones. */
const LineKeys: React.FC<{
  binding: string;
  os: OSType;
  pressed: boolean;
  /** Start changing them; absent while a take's going on. */
  onChange?: () => void;
  /** Tip anchor; drawn by the card so its edge can't clip it. */
  onTip?: (el: HTMLElement | null) => void;
  label?: string;
}> = ({ binding, os, pressed, onChange, onTip, label }) => {
  const keys = (
    <Keycaps
      className={onChange ? "" : "try-keys"}
      binding={binding}
      osType={os}
      size="line"
      pressed={pressed}
      lift={!!onChange}
    />
  );
  if (!onChange) return keys;
  const show = (ev: React.SyntheticEvent<HTMLElement>) =>
    onTip?.(ev.currentTarget);
  const hide = () => onTip?.(null);
  return (
    <button
      type="button"
      className="try-keys try-keys-change group/keycaps"
      aria-label={label}
      // The cursor stays in the note, so the next take still lands there.
      onMouseDown={(ev) => ev.preventDefault()}
      {...spaceDoesNotClick}
      onMouseEnter={show}
      onMouseLeave={hide}
      onFocus={(ev) => ev.currentTarget.matches(":focus-visible") && show(ev)}
      onBlur={hide}
      onClick={() => {
        hide();
        onChange();
      }}
    >
      {keys}
    </button>
  );
};

interface TryItProps {
  progress: { index: number; count: number };
  os: OSType;
  /** Open on All set (a separate mount from Try it's). */
  finished: boolean;
  /** The model is on disk. */
  ready: boolean;
  /** The model is still downloading, or its download stopped: dictation
   * can't type yet. */
  waiting: "downloading" | "failed" | null;
  /** Download status, in the footer (and All set's card) until ready. */
  download: React.ReactNode;
  /** Edit from All set's card, then return here. */
  onEdit: (to: "welcome") => void;
  onBack: () => void;
  /** Try it is done (or skipped): on to Try read. */
  onNext: () => void;
  onDone: () => void;
}

/**
 * Try it: a first real dictation into a note, held and then tapped. On All
 * set, what they set up, in a card they can still change.
 */
export const TryIt: React.FC<TryItProps> = ({
  progress,
  os,
  finished,
  ready,
  waiting,
  download,
  onEdit,
  onBack,
  onNext,
  onDone,
}) => {
  const { t } = useTranslation();
  const e = useTryEngine({ os });
  const anyDone = e.lessons.hold || e.lessons.tap;
  const { languages, atLogin, note, set } = useOnboardingStore();
  const { refreshAudioDevices, getSetting } = useSettings();
  const readKeys =
    os === "windows"
      ? (getSetting("bindings")?.read_aloud?.current_binding ?? "")
      : "";

  // The mic list isn't loaded until onboarding ends; load it for the picker.
  const silent = e.result.kind === "silent";
  useEffect(() => {
    if (silent) refreshAudioDevices();
  }, [silent, refreshAudioDevices]);

  // The last take ends the lessons: its card says so until Continue.
  const finale = e.result.kind === "finale";
  useEffect(() => {
    if (finale) e.dismiss();
  }, [finale]);

  /* ---------- changing the shortcut ---------- */

  const card = useRef<HTMLDivElement>(null);
  // The "Change" tip, placed over the keys from the card's corner.
  const [tip, setTip] = useState<{ x: number; y: number } | null>(null);
  const placeTip = (el: HTMLElement | null) => {
    const box = card.current?.getBoundingClientRect();
    if (!el || !box) return setTip(null);
    const keys = el.getBoundingClientRect();
    setTip({ x: keys.left + keys.width / 2 - box.left, y: keys.top - box.top });
  };
  const { capturing, partial } = e.capture;
  const captureHint = captureHintKey(partial);
  const keysLabel = keycapLabel(e.shortcut, os);

  /* ---------- what the card says ---------- */

  const say = ((): Say => {
    const instruction = (key: string): Say => ({
      shape: "instruction",
      id: key,
      line: (
        <Trans
          i18nKey={key}
          components={{
            keys: (
              <LineKeys
                binding={e.shortcut}
                os={os}
                pressed={e.keysDown}
                onChange={e.phase === "idle" ? e.capture.start : undefined}
                onTip={placeTip}
                label={t("onboarding.try.changeKeys", { keys: keysLabel })}
              />
            ),
          }}
        />
      ),
    });
    if (capturing)
      return {
        shape: "instruction",
        id: captureHint,
        line: (
          <>
            {t(captureHint)}{" "}
            <CapturedKeys
              partial={partial}
              osType={os}
              size="line"
              className="try-keys"
              slotClassName="try-slot"
            />
            <TextLink className="try-cancel" onClick={e.capture.cancel}>
              {t("onboarding.demo.cancel")}
            </TextLink>
          </>
        ),
      };
    // Only a noticeable wait replaces the (dimmed) line.
    if (e.phase === "typing" && e.waiting)
      return instruction("onboarding.try.watch");
    // Keys down: wait until hold vs. tap is known so the line changes once.
    if (e.phase !== "idle" && e.take)
      return instruction(
        e.take === "tap" ? "onboarding.try.tapAgain" : "onboarding.try.letGo",
      );

    const r = e.result;
    switch (r.kind) {
      case "done":
        return r.way === "hold"
          ? {
              shape: "outcome",
              id: "doneHold",
              line: t("onboarding.try.doneHold"),
              sub: t("onboarding.try.doneHoldNext"),
            }
          : {
              shape: "outcome",
              id: "doneTap",
              line: t("onboarding.try.doneTap"),
              sub: t("onboarding.try.doneTapNext"),
            };
      // Silent mic: offer the picker inline, keeping focus in the note.
      case "silent":
        return {
          shape: "problem",
          id: "silent",
          line: t("onboarding.try.silent"),
          sub: (
            <>
              {t("onboarding.try.silentSub")}
              <div
                className="try-mic-pick"
                aria-live="off"
                onMouseDown={(ev) => ev.preventDefault()}
              >
                <MicrophoneDropdown
                  placement="below"
                  tone="neutral"
                  onPicked={() => {
                    e.dismiss();
                    e.field.current?.focus({ preventScroll: true });
                  }}
                />
              </div>
            </>
          ),
        };
      case "nothingTyped":
      case "noWords":
        return {
          shape: "problem",
          id: r.kind,
          line: t(`onboarding.try.${r.kind}`),
          sub: t(`onboarding.try.${r.kind}Sub`),
        };
    }
    // Both ways done (just now, back from Try read, or a relaunch).
    if (!e.todo)
      return {
        shape: "outcome",
        id: "bothDone",
        line: t("onboarding.try.bothDone"),
        sub: t("onboarding.try.bothDoneSub"),
      };
    // Local Voice: before the model is on disk the shortcut can't type
    // yet, so the card says so and shows the download instead of the keys.
    // Stopped, the download's own line and Retry stand alone.
    if (waiting)
      return {
        shape: waiting === "failed" ? "problem" : "waiting",
        id: waiting,
        line: waiting === "failed" ? null : t("onboarding.try.waiting"),
        // The download's own lines: "Getting dictation ready", how much.
        sub: (
          <div className={waiting === "failed" ? "" : "try-wait-progress"}>
            {download}
          </div>
        ),
      };
    return instruction(
      e.todo === "hold" ? "onboarding.try.hold" : "onboarding.try.tapNext",
    );
  })();

  // Hide the tip on a new line, a take, or capture.
  useEffect(() => setTip(null), [say.id, e.phase, capturing]);

  const hint = finished ? (
    // On Linux, working here doesn't guarantee it works in other apps.
    os === "linux" ? (
      <LinuxGuide i18nKey="onboarding.linux.done" />
    ) : (
      t("onboarding.done.hint")
    )
  ) : !anyDone && os === "linux" ? (
    <LinuxGuide i18nKey="onboarding.linux.tryIt" />
  ) : (
    ""
  );
  // Skip before any take (dictation may not work here yet), Finish after
  // one, Continue once both are done, Done on All set.
  const primary = finished ? (
    <Button variant="primary" size="lg" onClick={onDone}>
      {t("onboarding.done.finish")}
    </Button>
  ) : !e.todo ? (
    <Button variant="primary" size="lg" onClick={onNext}>
      {t("onboarding.shell.continue")}
    </Button>
  ) : (
    <Button variant="outline" size="lg" onClick={onNext}>
      {t(anyDone ? "onboarding.try.finish" : "onboarding.try.skip")}
    </Button>
  );

  if (finished)
    return (
      <OnboardingShell
        progress={progress}
        onBack={onBack}
        hint={hint}
        primary={primary}
      >
        <div className="try-main">
          <ScreenTitle>{t("onboarding.done.title")}</ScreenTitle>
          <ScreenSub>
            <Trans
              i18nKey={
                os === "macos"
                  ? "onboarding.done.subMac"
                  : "onboarding.done.subPanel"
              }
              components={{
                keys: (
                  <Keycaps
                    className="try-sub-keys"
                    binding={e.shortcut}
                    osType={os}
                    size="line"
                    pressed={e.keysDown}
                  />
                ),
              }}
            />
          </ScreenSub>
          <TrayPanel
            os={os}
            languages={languages}
            ready={ready}
            download={download}
            shortcut={e.shortcut}
            readKeys={readKeys}
            keysDown={e.keysDown}
            capture={e.capture}
            atLogin={atLogin}
            onAtLogin={(on) => set({ atLogin: on })}
            onChangeLanguages={() => onEdit("welcome")}
          />
        </div>
      </OnboardingShell>
    );

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      hint={hint}
      primary={primary}
    >
      <div className="try-main">
        <ScreenTitle>{t("onboarding.try.title")}</ScreenTitle>
        <ScreenSub>{t("onboarding.try.subtitlePanel")}</ScreenSub>
        <div
          ref={card}
          className="try-card"
          data-shape={say.shape}
          role="status"
          aria-live="polite"
        >
          <div
            className="try-say"
            data-dim={(e.phase === "typing" && !e.waiting) || undefined}
          >
            {say.line && (
              <p key={`line:${say.id}`} className="try-say-main">
                {say.line}
              </p>
            )}
            {say.shape !== "instruction" && (
              <div key={`sub:${say.id}`} className="try-say-sub">
                {say.sub}
              </div>
            )}
          </div>
          {tip && (
            <span
              className="try-tip"
              aria-hidden="true"
              style={{ left: tip.x, top: tip.y }}
            >
              {t("onboarding.demo.change")}
            </span>
          )}
        </div>
        <div
          className="try-note"
          data-listening={e.phase === "listening" || undefined}
          // A click anywhere in the box puts the cursor in the note.
          onMouseDown={(ev) => {
            if (ev.target === e.field.current) return;
            ev.preventDefault();
            e.field.current?.focus();
          }}
        >
          <textarea
            ref={e.field}
            className="try-note-page"
            // Kept for Try read, which reads it back.
            defaultValue={note}
            onInput={(ev) => set({ note: ev.currentTarget.value })}
            placeholder={t("onboarding.try.placeholder")}
            aria-label={t("onboarding.try.noteLabel")}
            spellCheck={false}
          />
        </div>
      </div>
    </OnboardingShell>
  );
};

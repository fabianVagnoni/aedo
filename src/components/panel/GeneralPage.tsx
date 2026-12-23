import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
import { commands } from "@/bindings";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { SettingsGroup } from "../ui/SettingsGroup";
import { Slider } from "../ui/Slider";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { MicrophoneSelector } from "../settings/MicrophoneSelector";
import { ShortcutInput } from "../settings/ShortcutInput";
import { PreferredLanguages } from "../settings/PreferredLanguages";
import { CleanupToggle } from "../settings/CleanupToggle";
import { AutostartToggle } from "../settings/AutostartToggle";
import { ScreenWordsToggle } from "../settings/ScreenWordsToggle";
import { NavRow } from "./PanelPage";
import { DescribeSetting } from "./DescribeSetting";

/**
 * Whether Aedo can find the Downloads folder (voice notes watch it).
 * Assumed found until the answer arrives, so the note never flashes.
 */
function useDownloadsFound(enabled: boolean): boolean {
  const [found, setFound] = useState(true);
  useEffect(() => {
    if (!enabled) return;
    let current = true;
    commands
      .voiceNotesDownloadsFound()
      .then((ok) => current && setFound(ok))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [enabled]);
  return found;
}

/**
 * Settings' short page: what most people change. Every row says what it
 * does in a grey line under its title, as Home does, rather than behind an
 * info icon. Everything else, as Handy
 * has it, is under Advanced.
 */
export const GeneralPage: React.FC<{ onOpenMyWords: () => void }> = ({
  onOpenMyWords,
}) => {
  const { t } = useTranslation();
  const windows = useOsType() === "windows";
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const speed = getSetting("read_aloud_speed") ?? 1;
  const downloadsFound = useDownloadsFound(windows);
  const voiceNoteBinding = getSetting("bindings")?.transcribe_voice_note;
  const voiceNoteShortcut = formatKeyCombination(
    voiceNoteBinding?.current_binding ||
      voiceNoteBinding?.default_binding ||
      "alt+super+v",
    "windows",
  );
  const voiceNotesDescription = t("settings.panel.voiceNotesDescription", {
    shortcut: voiceNoteShortcut,
  });
  const wordCount = (getSetting("custom_words") ?? []).length;

  return (
    <div className="w-full space-y-5">
      <SettingsGroup title={t("settings.panel.microphone")}>
        <MicrophoneSelector descriptionMode="inline" layout="stacked" grouped />
        <ToggleSwitch
          checked={getSetting("always_on_microphone") ?? false}
          onChange={(on) => updateSetting("always_on_microphone", on)}
          isUpdating={isUpdating("always_on_microphone")}
          label={t("settings.panel.keepMicReady")}
          description={t("settings.panel.keepMicReadyTradeOff")}
          descriptionMode="inline"
          grouped
        />
      </SettingsGroup>
      <SettingsGroup title={t("settings.panel.shortcuts")}>
        <ShortcutInput
          shortcutId="transcribe"
          descriptionMode="inline"
          grouped
        />
        {windows && (
          <ShortcutInput
            shortcutId="read_aloud"
            descriptionMode="inline"
            grouped
          />
        )}
        {windows && (
          <ShortcutInput
            shortcutId="transcribe_voice_note"
            descriptionMode="inline"
            grouped
          />
        )}
        {windows && (
          <ShortcutInput
            shortcutId="paste_last"
            descriptionMode="inline"
            grouped
          />
        )}
      </SettingsGroup>
      <SettingsGroup title={t("settings.panel.dictation")}>
        <PreferredLanguages descriptionMode="inline" layout="stacked" grouped />
        <CleanupToggle descriptionMode="inline" grouped />
        <NavRow
          label={t("settings.panel.myWords")}
          inset
          detail={t("settings.panel.myWordsDetail", { count: wordCount })}
          onClick={onOpenMyWords}
        />
        <ScreenWordsToggle descriptionMode="inline" grouped />
      </SettingsGroup>
      {windows && (
        <SettingsGroup title={t("settings.panel.readAloud")}>
          <Slider
            value={speed}
            onChange={(value) => updateSetting("read_aloud_speed", value)}
            min={0.8}
            max={1.5}
            step={0.05}
            label={t("settings.panel.voiceSpeed")}
            description={t("settings.panel.voiceSpeedDescription")}
            descriptionMode="inline"
            grouped
            formatValue={(value) =>
              t("settings.panel.voiceSpeedValue", {
                speed: value.toFixed(2).replace(/0$/, ""),
              })
            }
          />
        </SettingsGroup>
      )}
      {windows && (
        <SettingsGroup title={t("settings.panel.voiceNotes")}>
          <ToggleSwitch
            checked={getSetting("voice_notes_enabled") ?? true}
            onChange={(on) => updateSetting("voice_notes_enabled", on)}
            isUpdating={isUpdating("voice_notes_enabled")}
            label={t("settings.panel.voiceNotesLabel")}
            description={
              downloadsFound
                ? voiceNotesDescription
                : `${voiceNotesDescription} ${t("settings.panel.voiceNotesNoDownloads")}`
            }
            descriptionMode="inline"
            grouped
          />
          <DescribeSetting />
        </SettingsGroup>
      )}
      <SettingsGroup title={t("settings.advanced.groups.app")}>
        <AutostartToggle descriptionMode="inline" grouped />
      </SettingsGroup>
    </div>
  );
};

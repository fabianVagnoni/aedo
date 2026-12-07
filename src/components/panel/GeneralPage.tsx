import React from "react";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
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
      <SettingsGroup title={t("settings.advanced.groups.app")}>
        <AutostartToggle descriptionMode="inline" grouped />
      </SettingsGroup>
    </div>
  );
};

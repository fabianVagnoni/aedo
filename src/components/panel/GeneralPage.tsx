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

/**
 * Settings' short page: what most people change. Everything else, as Handy
 * has it, is under Advanced.
 */
export const GeneralPage: React.FC = () => {
  const { t } = useTranslation();
  const windows = useOsType() === "windows";
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const speed = getSetting("read_aloud_speed") ?? 1;

  return (
    <div className="w-full space-y-5">
      <SettingsGroup title={t("settings.panel.microphone")}>
        <MicrophoneSelector descriptionMode="tooltip" grouped />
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
        <ShortcutInput shortcutId="transcribe" grouped />
        {windows && <ShortcutInput shortcutId="read_aloud" grouped />}
      </SettingsGroup>
      <SettingsGroup title={t("settings.panel.dictation")}>
        <PreferredLanguages descriptionMode="tooltip" grouped />
        <CleanupToggle descriptionMode="tooltip" grouped />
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
            grouped
            formatValue={(value) =>
              t("settings.panel.voiceSpeedValue", {
                speed: value.toFixed(2).replace(/0$/, ""),
              })
            }
          />
        </SettingsGroup>
      )}
    </div>
  );
};

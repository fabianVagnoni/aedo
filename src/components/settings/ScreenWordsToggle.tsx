import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface ScreenWordsToggleProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

// Local Voice: opt-in spelling of names seen on screen (src-tauri/src/vocabulary).
export const ScreenWordsToggle: React.FC<ScreenWordsToggleProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    return (
      <ToggleSwitch
        checked={getSetting("screen_words_enabled") ?? false}
        onChange={(enabled) => updateSetting("screen_words_enabled", enabled)}
        isUpdating={isUpdating("screen_words_enabled")}
        label={t("settings.panel.screenWords")}
        description={t("settings.panel.screenWordsDetail")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);

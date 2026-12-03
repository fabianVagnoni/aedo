import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface CleanupToggleProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

// Local Voice: the local cleanup pass on the main shortcut (src-tauri/src/cleanup).
export const CleanupToggle: React.FC<CleanupToggleProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const enabled = getSetting("cleanup_enabled") ?? true;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(nextEnabled) =>
          updateSetting("cleanup_enabled", nextEnabled)
        }
        isUpdating={isUpdating("cleanup_enabled")}
        label={t("settings.general.cleanup.title")}
        description={t("settings.general.cleanup.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  },
);

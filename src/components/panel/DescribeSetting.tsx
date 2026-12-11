import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettings } from "@/hooks/useSettings";
import { useDescribeDownload } from "@/hooks/useDescribeDownload";
import { commands, type DescribeAssetsProgress } from "@/bindings";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { TextLink } from "../ui/TextLink";

/**
 * Whether descriptions can run here (Windows x64 with a GPU the server can
 * use). Hidden until the answer arrives, so the switch never flashes.
 */
function useDescribeAvailable(): boolean {
  const [available, setAvailable] = useState(false);
  useEffect(() => {
    let current = true;
    commands
      .describeAvailable()
      .then((ok) => current && setAvailable(ok))
      .catch(() => {});
    return () => {
      current = false;
    };
  }, []);
  return available;
}

/** Whole percent done, 0 until the total is known. */
const percentOf = ({ downloaded, total }: DescribeAssetsProgress): number =>
  total > 0 ? Math.min(100, Math.floor((downloaded * 100) / total)) : 0;

/**
 * "Describe stickers and videos", under the voice-notes switch in General
 * (Windows with a usable GPU only): its 5.2 GB download with progress, Try
 * again when it fails, and a way to remove the model (or what of it is on
 * disk) once it is off. See
 * `src-tauri/src/voice_notes/describe`.
 */
export const DescribeSetting: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const available = useDescribeAvailable();
  const enabled = getSetting("describe_enabled") ?? false;
  const { progress, serverMissing, retry, remove } = useDescribeDownload(
    available,
    enabled,
  );
  if (!available) return null;

  const ready = progress?.state === "ready";
  // Just turned on, before the first progress arrives, counts as starting.
  const downloading =
    progress?.state === "downloading" ||
    (enabled && progress?.state === "missing");
  const failed = progress?.state === "failed" && enabled;
  // Whole or partial model files: a download turned off midway leaves up to 5 GB.
  const onDisk =
    ready || (progress?.state === "missing" && progress.downloaded > 0);
  const percent = progress ? percentOf(progress) : 0;
  const description = t("settings.panel.describeDescription");
  // "…One download of 5.2 GB." becomes "…One download of 5.2 GB and up to 65 MB for what it runs on."
  const withServer =
    serverMissing && !ready
      ? `${description.replace(/\.$/, "")} ${t("settings.panel.describeServerToo")}.`
      : description;

  // One block, so the group's dividers don't cut the progress off its switch.
  return (
    <div>
      <ToggleSwitch
        checked={enabled}
        onChange={(on) => updateSetting("describe_enabled", on)}
        isUpdating={isUpdating("describe_enabled")}
        label={t("settings.panel.describeLabel")}
        description={withServer}
        descriptionMode="inline"
        grouped
      />
      {downloading && (
        <div role="status" className="flex flex-col gap-[6px] px-4 pb-3">
          <p className="m-0 text-xs text-ink-3 tabular-nums">
            {t("settings.panel.describeDownloading", { percent })}
          </p>
          <div className="h-[4px] overflow-hidden rounded-full bg-wash">
            <div
              className="h-full rounded-full bg-logo-primary transition-[width] duration-300"
              style={{ width: `${Math.max(percent, 2)}%` }}
            />
          </div>
        </div>
      )}
      {failed && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-x-3 px-4 pb-3"
        >
          <p className="m-0 text-xs text-warning">
            {t("settings.panel.describeFailed")}
          </p>
          <TextLink onClick={retry}>
            {t("settings.panel.describeRetry")}
          </TextLink>
        </div>
      )}
      {onDisk && !enabled && (
        <div className="px-4 pb-3">
          <TextLink onClick={remove}>
            {t("settings.panel.describeRemove")}
          </TextLink>
        </div>
      )}
    </div>
  );
};

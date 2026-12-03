import React from "react";
import { InfoTooltip } from "./InfoTooltip";

interface SettingContainerProps {
  title: string;
  description: string;
  children: React.ReactNode;
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  layout?: "horizontal" | "stacked";
  disabled?: boolean;
  tooltipPosition?: "top" | "bottom";
  /** Horizontal only: the control takes the row's free width, for content that fits itself to it. */
  grow?: boolean;
}

export const SettingContainer: React.FC<SettingContainerProps> = ({
  title,
  description,
  children,
  descriptionMode = "tooltip",
  grouped = false,
  layout = "horizontal",
  disabled = false,
  tooltipPosition = "top",
  grow = false,
}) => {
  const info = (
    <InfoTooltip
      text={description}
      placement={tooltipPosition === "bottom" ? "below" : "above"}
    />
  );

  const containerClasses = grouped
    ? "px-4 p-2"
    : "px-4 p-2 rounded-lg border border-line";

  if (layout === "stacked") {
    if (descriptionMode === "tooltip") {
      return (
        <div className={containerClasses}>
          <div className="flex items-center gap-2 mb-2">
            <h3
              className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
            >
              {title}
            </h3>
            {info}
          </div>
          <div className="w-full">{children}</div>
        </div>
      );
    }

    return (
      <div className={containerClasses}>
        <div className="mb-2">
          <h3 className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}>
            {title}
          </h3>
          <p className={`text-xs text-ink-3 ${disabled ? "opacity-50" : ""}`}>
            {description}
          </p>
        </div>
        <div className="w-full">{children}</div>
      </div>
    );
  }

  // Horizontal layout (default). Local Voice: in the narrow panel a control
  // that doesn't fit beside its title wraps under it, to the end.
  const horizontalContainerClasses = `${
    grouped
      ? "flex flex-wrap items-center justify-between gap-x-3 gap-y-1.5 min-h-12 px-4 p-2"
      : "flex flex-wrap items-center justify-between gap-x-3 gap-y-1.5 min-h-12 px-4 p-2 rounded-lg border border-line"
  }`;
  const titleClasses = grow
    ? "max-w-2/3 shrink-0"
    : "min-w-0 flex-1 basis-[150px]";
  const controlClasses = grow
    ? "relative flex min-w-0 flex-1 justify-end"
    : "relative ms-auto max-w-full";

  if (descriptionMode === "tooltip") {
    return (
      <div className={horizontalContainerClasses}>
        <div className={titleClasses}>
          <div className="flex items-center gap-2">
            <h3
              className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
            >
              {title}
            </h3>
            {info}
          </div>
        </div>
        <div className={controlClasses}>{children}</div>
      </div>
    );
  }

  // Local Voice: the description runs under the title and the control, the
  // row's full width, so a short line doesn't wrap beside the control.
  return (
    <div className={horizontalContainerClasses}>
      <div className={titleClasses}>
        <h3 className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}>
          {title}
        </h3>
      </div>
      <div className={controlClasses}>{children}</div>
      <p
        className={`-mt-1.5 basis-full text-xs text-ink-3 ${disabled ? "opacity-50" : ""}`}
      >
        {description}
      </p>
    </div>
  );
};

import React from "react";

/** The product name. A name, not copy, so it is never translated. */
export const APP_NAME = "Local Voice";

// Five bars of a voice level, as in the tray icon (src-tauri/resources).
const BARS = [18, 32, 46, 32, 18];

/** Local Voice's glyph; drawn in the current text color. */
export const LocalVoiceGlyph: React.FC<{
  size?: number;
  className?: string;
}> = ({ size = 20, className = "" }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    className={className}
    fill="currentColor"
    aria-hidden="true"
  >
    {BARS.map((h, i) => (
      <rect
        key={i}
        x={4 + i * 12}
        y={(64 - h) / 2}
        width={8}
        height={h}
        rx={4}
      />
    ))}
  </svg>
);

/** The glyph and the name, side by side. */
export const LocalVoiceWordmark: React.FC<{
  size?: "sm" | "lg";
  className?: string;
}> = ({ size = "sm", className = "" }) => (
  <span
    className={`inline-flex items-center gap-[6px] font-display font-[650] tracking-[-0.01em] text-text ${
      size === "lg" ? "text-[20px]" : "text-[15px]"
    } ${className}`}
  >
    <LocalVoiceGlyph size={size === "lg" ? 24 : 18} />
    {APP_NAME}
  </span>
);

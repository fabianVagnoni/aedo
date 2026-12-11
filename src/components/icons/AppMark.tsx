import React from "react";

/** The product name. A name, not copy, so it is never translated. */
export const APP_NAME = "Aedo";

/** The lyre, as in the app and tray icons (src-tauri/icons/source). Its
 * three strings are voice bars. */
const LYRE =
  "M6 11c4-4 11-3 11 5 0 6-4 10-4 17 0 12 8.5 22 19 22s19-10 19-22c0-7-4-11-4-17 0-8 7-9 11-5";
const STRINGS = "M25.5 26v14M32 20v25M38.5 26v14";

/** Aedo's glyph, the lyre; drawn in the current text color. */
export const AppGlyph: React.FC<{
  size?: number;
  className?: string;
}> = ({ size = 20, className = "" }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    className={className}
    fill="none"
    stroke="currentColor"
    // Thicker when small, so the lyre holds at 16-24 px.
    strokeWidth={size < 28 ? 4.6 : 3.6}
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    <path d={LYRE} />
    <path d={STRINGS} />
  </svg>
);

/** "aedo" in round, single-stroke letters: a, e, d and o share one circle
 * (x-height 100). Drawn, not typed, so it looks the same on every machine.
 * The stroke is 8 at display sizes and 12 when small, so it stays over a
 * pixel and matches the glyph's weight. */
export const AppLettering: React.FC<{
  height: number;
  className?: string;
}> = ({ height, className = "" }) => (
  <svg
    height={height}
    viewBox="-6 -68 466 174"
    className={className}
    fill="none"
    stroke="currentColor"
    strokeWidth={height < 24 ? 12 : 8}
    strokeLinecap="round"
    role="img"
    aria-label={APP_NAME}
  >
    <circle cx="50" cy="50" r="46" />
    <path d="M96 4V96" />
    <path d="M122 50H214A46 46 0 1 0 203.24 79.57" />
    <circle cx="286" cy="50" r="46" />
    <path d="M332 -62V96" />
    <circle cx="404" cy="50" r="46" />
  </svg>
);

/** The glyph and the name, side by side. */
export const AppWordmark: React.FC<{
  size?: "sm" | "lg";
  className?: string;
}> = ({ size = "sm", className = "" }) => (
  <span
    className={`inline-flex items-center gap-[7px] text-text ${className}`}
  >
    <AppGlyph size={size === "lg" ? 26 : 20} className="text-mark" />
    <AppLettering height={size === "lg" ? 21 : 16} />
  </span>
);

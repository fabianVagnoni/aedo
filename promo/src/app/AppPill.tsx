import { useEffect, useRef, useState } from "react";
import { continueRender, delayRender, Easing } from "remotion";
import i18n from "@/i18n";
import RecordingOverlay from "@/overlay/RecordingOverlay";
import "./app.css";
import {
  drivePill,
  installBackend,
  seekAnimations,
  setLanguage,
  type PillState,
} from "./backend";

/** The overlay window's two sizes (src-tauri/src/overlay.rs). */
const LIVE_WINDOW = { width: 400, height: 120 };
const SMALL_WINDOW = { width: 266, height: 50 };
/** The pill's width closed and open (RecordingOverlay.css). */
const CLOSED_WIDTH = 184;
const OPEN_WIDTH = 392;
/** The app's own curve for opening. */
const glide = Easing.bezier(0.22, 1, 0.36, 1);

export type AppPillProps = {
  state: PillState;
  lang: "es" | "en";
  /** Times real size. */
  scale: number;
  /** Where it grows from when it is enlarged. */
  anchor?: "top left" | "bottom center";
};

/** Aedo's real recording pill, showing exactly `state`. */
export const AppPill: React.FC<AppPillProps> = ({
  state,
  lang,
  scale,
  anchor = "top left",
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  // Before the pill mounts: it reads its words and starts listening at once.
  useState(() => {
    installBackend();
    setLanguage(lang);
    void i18n.changeLanguage(lang);
    document.documentElement.dataset.theme = "light";
  });

  const key = JSON.stringify(state);
  useEffect(() => {
    const handle = delayRender(`pill: ${state.mode}`);
    let current = true;
    void drivePill(state).then(() => {
      if (current && rootRef.current) {
        seekAnimations(rootRef.current, state.sinceMs);
        smoothBars(rootRef.current);
      }
      continueRender(handle);
    });
    return () => {
      current = false;
      continueRender(handle);
    };
  }, [key]);

  const openness = state.mode === "live" ? glide(state.openness) : 1;
  const width = CLOSED_WIDTH + (OPEN_WIDTH - CLOSED_WIDTH) * openness;
  return (
    <div
      ref={rootRef}
      className="aedo-app aedo-pill"
      style={{
        // The pill places itself against its window: this box.
        position: "relative",
        ...(state.mode === "reading" ? SMALL_WINDOW : LIVE_WINDOW),
        transform: `scale(${scale})`,
        transformOrigin: anchor,
        ["--ov-open-w" as string]: `${width}px`,
      }}
    >
      <RecordingOverlay />
    </div>
  );
};

const FULL_BAR = 18;
const BAR_RADIUS = 2;

/** Enlarged with a transform, a bar's height snaps to whole real-size pixels,
 *  and the bars would step. A stretched full bar doesn't snap. */
function smoothBars(root: HTMLElement): void {
  for (const bar of root.querySelectorAll<HTMLElement>(".swave i")) {
    const stretch = parseFloat(bar.style.height) / FULL_BAR;
    bar.style.transform = `scaleY(${stretch})`;
    bar.style.borderRadius = `${BAR_RADIUS}px / ${BAR_RADIUS / stretch}px`;
    bar.style.minHeight = `${FULL_BAR}px`;
  }
}

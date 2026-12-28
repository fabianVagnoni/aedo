import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { continueRender, delayRender, useCurrentScale } from "remotion";
import type { VoiceNote } from "@/bindings";
import i18n from "@/i18n";
import VoiceNoteCard from "@/voicenote/VoiceNoteCard";
import "../../../src/App.css";
import "../../../src/voicenote/voiceNote.css";
import "./app.css";
import { cardHeight, driveCard, installBackend, primeCard } from "./backend";

const CARD_WIDTH = 360;
/** The least a scrollbar thumb measures, and its clear ends (App.css). */
const THUMB_MIN = 32;
const THUMB_ENDS = 3;

type Thumb = { top: number; height: number };

export type AppCardProps = {
  note: VoiceNote;
  lang: "es" | "en";
  /** Times real size. */
  scale: number;
  /** 0 is the start of the text, 1 the end. */
  scroll: number;
  /** The edge that stays put as the card grows. In the app, the bottom. */
  anchor?: "top" | "bottom";
};

/** Aedo's real voice-message card, showing exactly `note`. */
export const AppCard: React.FC<AppCardProps> = ({
  note,
  lang,
  scale,
  scroll,
  anchor = "top",
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState<Thumb | null>(null);
  const canvasScale = useCurrentScale();
  // Before the card mounts: it calls the backend and reads its words at once.
  useState(() => {
    installBackend();
    void i18n.changeLanguage(lang);
    document.documentElement.dataset.theme = "light";
  });

  const key = JSON.stringify(note);
  useLayoutEffect(() => primeCard(note), [key]);

  useEffect(() => {
    const handle = delayRender(`card: ${note.state.state}`);
    let current = true;
    void driveCard(note).then(() => {
      const root = rootRef.current;
      if (current && root) {
        root.style.setProperty(
          "--card-height",
          `${cardHeight(scale * canvasScale)}px`,
        );
        setThumb(scrollTo(root, scroll));
      }
      continueRender(handle);
    });
    return () => {
      current = false;
      continueRender(handle);
    };
  }, [key, scale, canvasScale, scroll]);

  return (
    <div
      ref={rootRef}
      className={`aedo-app ${thumb ? "scrolls" : ""}`}
      style={{
        position: "relative",
        width: CARD_WIDTH,
        transform: `scale(${scale})`,
        transformOrigin: anchor === "top" ? "0 0" : "0 100%",
      }}
    >
      <VoiceNoteCard />
      {thumb && <div className="film-thumb" style={thumb} />}
    </div>
  );
};

/** Scrolls the card's text and says where the app would draw the thumb. */
function scrollTo(root: HTMLElement, part: number): Thumb | null {
  const box = root.querySelector<HTMLElement>(".overflow-y-auto");
  if (!box || box.scrollHeight <= box.clientHeight) return null;
  root.classList.add("scrolls");
  box.scrollTop = part * (box.scrollHeight - box.clientHeight);
  const track = box.clientHeight;
  const height = Math.max(THUMB_MIN, (track * track) / box.scrollHeight);
  const travel = box.scrollTop / (box.scrollHeight - track);
  return {
    top: box.offsetTop + travel * (track - height) + THUMB_ENDS,
    height: height - 2 * THUMB_ENDS,
  };
}

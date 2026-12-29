import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { continueRender, delayRender, useCurrentScale } from "remotion";
import type { VoiceNote } from "@/bindings";
import i18n from "@/i18n";
import VoiceNoteCard from "@/voicenote/VoiceNoteCard";
import "../../../src/App.css";
import "../../../src/voicenote/voiceNote.css";
import { CLAY } from "../kit/brand";
import "./app.css";
import { cardHeight, driveCard, installBackend, primeCard } from "./backend";

const CARD_WIDTH = 360;
/** The least a scrollbar thumb measures, and its clear ends (App.css). */
const THUMB_MIN = 32;
const THUMB_ENDS = 3;

type Thumb = { top: number; height: number };
/** One stretch of underline, in the card's own px, and the top of its line. */
type Stroke = { x: number; y: number; width: number; top: number };
type Box = { x: number; y: number; width: number; height: number };
/** How much the rest of the text steps back behind the underlined sentence. */
const STEP_BACK = 0.6;

export type AppCardProps = {
  note: VoiceNote;
  lang: "es" | "en";
  /** Times real size. */
  scale: number;
  /** 0 is the start of the text, 1 the end. */
  scroll: number;
  /** The edge that stays put as the card grows. In the app, the bottom. */
  anchor?: "top" | "bottom";
  /** The film's own mark under the last sentence, drawn from 0 to 1. */
  underline?: number;
};

/** Aedo's real voice-message card, showing exactly `note`. */
export const AppCard: React.FC<AppCardProps> = ({
  note,
  lang,
  scale,
  scroll,
  anchor = "top",
  underline = 0,
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState<Thumb | null>(null);
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [rest, setRest] = useState<Box[]>([]);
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
        const found =
          underline > 0 ? underLastSentence(root, scale * canvasScale) : [];
        setStrokes(found);
        setRest(
          found.length ? before(found[0], root, scale * canvasScale) : [],
        );
      }
      continueRender(handle);
    });
    return () => {
      current = false;
      continueRender(handle);
    };
  }, [key, scale, canvasScale, scroll, underline > 0]);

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
      {/* A path, because a box would snap to whole pixels before it is
          enlarged, and no two lines would be as thick. */}
      {strokes.length > 0 && (
        <svg className="film-underline">
          {rest.map((box) => (
            <rect
              key={box.y}
              {...box}
              fill="var(--color-background)"
              opacity={STEP_BACK * underline}
            />
          ))}
          <path
            d={drawn(strokes, underline)
              .map(({ x, y, width }) => `M${x} ${y}h${width}`)
              .join("")}
            stroke={CLAY}
            strokeWidth={1.6}
            strokeLinecap="round"
          />
        </svg>
      )}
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

/** Where the text's last sentence is, one stretch per line. */
function underLastSentence(root: HTMLElement, drawnScale: number): Stroke[] {
  const node = [...root.querySelectorAll(".overflow-y-auto p")].at(
    -1,
  )?.lastChild;
  if (!(node instanceof Text)) return [];
  const from = node.data.search(/[^.?!…]+[.?!…]*\s*$/);
  const origin = root.getBoundingClientRect();
  const lines: Stroke[] = [];
  // Word by word: a whole line's box would include the space after it.
  for (const { 0: word, index } of node.data.slice(from).matchAll(/\S+/g)) {
    const range = document.createRange();
    range.setStart(node, from + index);
    range.setEnd(node, from + index + word.length);
    const box = range.getBoundingClientRect();
    const x = (box.left - origin.left) / drawnScale;
    const y = (box.bottom - origin.top) / drawnScale;
    const line = lines.find((l) => Math.abs(l.y - y) < 1);
    if (line) line.width = x + box.width / drawnScale - line.x;
    else {
      const top = (box.top - origin.top) / drawnScale;
      lines.push({ x, y, width: box.width / drawnScale, top });
    }
  }
  return lines;
}

/** The text before the last sentence: the lines above it, and what comes before
 *  it on its own first line. */
function before(first: Stroke, root: HTMLElement, drawnScale: number): Box[] {
  const box = root.querySelector(".overflow-y-auto");
  const text = [...(box?.querySelectorAll("p") ?? [])].at(-1);
  if (!box || !text) return [];
  const origin = root.getBoundingClientRect();
  const words = text.getBoundingClientRect();
  const x = (words.left - origin.left) / drawnScale;
  const top = Math.max(words.top, box.getBoundingClientRect().top);
  const y = (top - origin.top) / drawnScale;
  return [
    { x, y, width: words.width / drawnScale, height: first.top - y },
    // Up to the space, or it would touch the sentence's first letter.
    { x, y: first.top, width: first.x - x - 1, height: first.y - first.top },
  ].filter(({ width, height }) => width > 0 && height > 0);
}

/** The first `part` of the strokes, as a pen would leave them. */
function drawn(strokes: Stroke[], part: number): Stroke[] {
  let left = part * strokes.reduce((sum, s) => sum + s.width, 0);
  return strokes.flatMap((stroke) => {
    const width = Math.min(stroke.width, left);
    left -= width;
    return width > 0 ? { ...stroke, width } : [];
  });
}

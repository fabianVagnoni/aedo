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
import { restOf, sentenceIn, type Box, type Stroke } from "./marks";

const CARD_WIDTH = 360;
/** The least a scrollbar thumb measures, and its clear ends (App.css). */
const THUMB_MIN = 32;
const THUMB_ENDS = 3;

type Thumb = { top: number; height: number };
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
  /** The film's own mark: this sentence underlined, from 0 to 1, while the rest
   *  steps back. */
  mark?: { text: string; part: number };
};

/** Aedo's real voice-message card, showing exactly `note`. */
export const AppCard: React.FC<AppCardProps> = ({
  note,
  lang,
  scale,
  scroll,
  anchor = "top",
  mark,
}) => {
  const rootRef = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState<Thumb | null>(null);
  const [strokes, setStrokes] = useState<Stroke[]>([]);
  const [rest, setRest] = useState<Box[]>([]);
  const canvasScale = useCurrentScale();
  const underline = mark?.part ?? 0;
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
        const drawnScale = scale * canvasScale;
        const found =
          mark && underline > 0
            ? strokesUnder(mark.text, root, drawnScale)
            : [];
        setStrokes(found);
        setRest(found.length ? restOf(textBox(root, drawnScale), found) : []);
      }
      continueRender(handle);
    });
    return () => {
      current = false;
      continueRender(handle);
    };
  }, [key, scale, canvasScale, scroll, mark?.text, underline > 0]);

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

/** The message's words, the last paragraph on the card. */
const wordsOn = (root: HTMLElement) =>
  [...root.querySelectorAll(".overflow-y-auto p")].at(-1);

/** Where a sentence is on the card, one stretch per line. */
function strokesUnder(
  sentence: string,
  root: HTMLElement,
  drawnScale: number,
): Stroke[] {
  const node = wordsOn(root)?.lastChild;
  if (!(node instanceof Text)) return [];
  const found = sentenceIn(node.data, sentence);
  if (!found) throw new Error(`The card doesn't say "${sentence}"`);
  const origin = root.getBoundingClientRect();
  const lines: Stroke[] = [];
  // Word by word: a whole line's box would include the space after it.
  for (const { 0: word, index } of sentence.matchAll(/\S+/g)) {
    const range = document.createRange();
    range.setStart(node, found.from + index);
    range.setEnd(node, found.from + index + word.length);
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

/** The part of the message's words that the card's window shows. */
function textBox(root: HTMLElement, drawnScale: number): Box {
  const origin = root.getBoundingClientRect();
  const window = root
    .querySelector(".overflow-y-auto")!
    .getBoundingClientRect();
  const words = wordsOn(root)!.getBoundingClientRect();
  const top = Math.max(words.top, window.top);
  return {
    x: (words.left - origin.left) / drawnScale,
    y: (top - origin.top) / drawnScale,
    width: words.width / drawnScale,
    height: (Math.min(words.bottom, window.bottom) - top) / drawnScale,
  };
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

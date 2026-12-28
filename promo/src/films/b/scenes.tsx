import { AppPill } from "../../app/AppPill";
import type { PillState } from "../../app/backend";
import { BigLine, Label } from "../../kit/BigLine";
import { BLACK, CLAY, CLAY_ON_BLACK, SELECTION, SERIF } from "../../kit/brand";
import { EndCard } from "../../kit/EndCard";
import { Ground } from "../../kit/Ground";
import { keyCentres, Keycaps } from "../../kit/Keycaps";
import { MailWindow } from "../../kit/MailWindow";
import { Pointer } from "../../kit/Pointer";
import { Strings } from "../../kit/Strings";
import { shot } from "../../kit/timing";
import type { TakeB } from "../../takes/types";
import type { SceneProps } from "../a/scenes";
import { CLOSING_KEYS_MS, LINES_B, timelineB, type ShotIdB } from "./timeline";

const READ_KEYS = ["Alt", "Win"];
const TALK_KEYS = ["Ctrl", "Win"];
const KEY = 140;
const KEYS_Y = 857;
const READ_KEYS_X = 1800 - 2 * KEY - 22;
const TALK_KEYS_X = 120;
const SECOND_KEY_MS = 70;

/** The message stays at the top. Under it, the film speaks. */
const CAPTION_Y = 396;
const PILL_BOTTOM = 770;
const LINE_SIZE = 165;

/** Where selecting Sam's message leaves the pointer. */
const AFTER_SAM = { x: 1010, y: 296 };

/** Big enough for its smallest words to be read on a phone. */
const PILL = 3.36;
/** The live pill's window (src-tauri/src/overlay.rs). */
const LIVE_WIDTH = 400;
const READING_WIDTH = 266;
/** How long the pill takes to open (RecordingOverlay.css). */
const OPEN_MS = 460;

export const SceneB: React.FC<SceneProps<ShotIdB, TakeB>> = ({
  id,
  ms,
  take,
  width,
  height,
}) => {
  const timeline = timelineB(take);
  const { fromMs, toMs } = shot(timeline, id);
  const since = ms - fromMs;
  const frame = { width, height };
  const answerMs = shot(timeline, "answer").fromMs;
  const pressedMs = toMs - fromMs - take.readDelayMs;

  const scene = () => {
    switch (id) {
      case "select":
        return (
          <>
            <Strings
              {...frame}
              xs={keyCentres(READ_KEYS_X, 2, KEY)}
              toY={KEYS_Y + 14}
              ms={since}
              plucks={[
                { string: 0, atMs: pressedMs },
                { string: 1, atMs: pressedMs + SECOND_KEY_MS },
              ]}
            />
            <MailWindow sam={take.samText} selected={1} />
            {since > pressedMs + SECOND_KEY_MS && (
              <Reading {...frame} sinceMs={since - pressedMs} />
            )}
            <Keycaps
              names={READ_KEYS}
              x={READ_KEYS_X}
              y={KEYS_Y}
              size={KEY}
              ms={since}
              downAt={[pressedMs, pressedMs + SECOND_KEY_MS]}
            />
            <Pointer {...AFTER_SAM} />
          </>
        );
      case "read":
        return (
          <>
            <Caption take={take} ms={since} />
            <MailWindow sam={take.samText} selected={1} />
            <Reading {...frame} sinceMs={since + take.readDelayMs} />
            <Pointer {...AFTER_SAM} />
            <Label x={120} y={960}>
              AI voice: Aedo itself, on a laptop with an RTX 5070
            </Label>
          </>
        );
      case "lineRead":
        return (
          <>
            <BigLine x={120} y={610} size={LINE_SIZE}>
              {LINES_B.lineRead}
            </BigLine>
            <MailWindow sam={take.samText} />
          </>
        );
      case "answer":
      case "working":
        return (
          <>
            <Strings
              {...frame}
              xs={keyCentres(TALK_KEYS_X, 2, KEY)}
              toY={KEYS_Y + 14}
              ms={since}
              hum={id === "answer" ? 0.25 : 0}
              plucks={
                id === "answer"
                  ? [
                      { string: 0, atMs: -SECOND_KEY_MS },
                      { string: 1, atMs: 0 },
                    ]
                  : [
                      { string: 0, atMs: 0 },
                      { string: 1, atMs: 40 },
                    ]
              }
            />
            <MailWindow sam={take.samText} reply="" />
            <Pill
              {...frame}
              left={width - 120 - (LIVE_WIDTH - 4) * PILL}
              windowWidth={LIVE_WIDTH}
              state={dictationAt(take, ms - answerMs)}
            />
            <Keycaps
              names={TALK_KEYS}
              x={TALK_KEYS_X}
              y={KEYS_Y}
              size={KEY}
              ms={since}
              downAt={id === "answer" ? [-SECOND_KEY_MS, 0] : [-1000, -1000]}
              upAt={id === "working" ? 0 : undefined}
            />
          </>
        );
      case "written":
        return (
          <>
            <Said take={take} ms={since} />
            <MailWindow sam={take.samText} reply={take.reply} />
          </>
        );
      case "lineWrite":
        return (
          <>
            <BigLine x={120} y={724} size={LINE_SIZE}>
              {LINES_B.lineWrite}
            </BigLine>
            <MailWindow sam={take.samText} reply={take.reply} />
          </>
        );
      case "card":
      case "closing": {
        const selected =
          id === "closing" ? Math.min(1, Math.max(0, (since - 700) / 500)) : 0;
        return (
          <>
            <EndCard
              width={width}
              smallPrint={[
                "For Windows. Built on Handy (MIT). Shown on a laptop with an RTX 5070.",
              ]}
            >
              <span data-line style={{ fontFamily: SERIF, fontSize: 72 }}>
                <Closing text={take.closingText} part={selected} />
              </span>
            </EndCard>
            {id === "closing" && since > CLOSING_KEYS_MS && (
              <Reading
                {...frame}
                bottom={880}
                sinceMs={since - CLOSING_KEYS_MS}
              />
            )}
            {id === "closing" && <Pointer x={1722} y={506} />}
          </>
        );
      }
    }
  };
  return (
    <Ground color={groundAt(id, since)} {...frame}>
      {scene()}
    </Ground>
  );
};

/** Near-black while text becomes a voice, clay while a voice becomes text. */
function groundAt(id: ShotIdB, since: number): string {
  if (id === "select" || id === "read" || id === "lineRead") return BLACK;
  if (id === "closing" && since >= CLOSING_KEYS_MS) return BLACK;
  return CLAY;
}

const Pill: React.FC<{
  left: number;
  bottom?: number;
  windowWidth: number;
  height: number;
  state: PillState;
}> = ({ left, bottom = 980, windowWidth, height, state }) => (
  <div
    style={{
      position: "absolute",
      left: left + (windowWidth * (PILL - 1)) / 2,
      bottom: height - bottom,
    }}
  >
    <AppPill state={state} lang="en" scale={PILL} anchor="bottom center" />
  </div>
);

const Reading: React.FC<{
  width: number;
  height: number;
  bottom?: number;
  sinceMs: number;
}> = ({ width, height, bottom = PILL_BOTTOM, sinceMs }) => (
  <Pill
    left={(width - READING_WIDTH * PILL) / 2}
    bottom={bottom}
    windowWidth={READING_WIDTH}
    height={height}
    state={{ mode: "reading", sinceMs }}
  />
);

/** The film's own caption: the sentence being read, word by word. */
const Caption: React.FC<{ take: TakeB; ms: number }> = ({ take, ms }) => {
  const now = take.readWords.findLastIndex((w) => w.atMs <= ms);
  const ends = take.readWords.flatMap((w, i) =>
    /[.?!,]$/.test(w.text) ? i : [],
  );
  const last = ends.find((i) => i >= now) ?? take.readWords.length - 1;
  const first = (ends.findLast((i) => i < now) ?? -1) + 1;
  return (
    <BigLine x={120} y={CAPTION_Y} size={112}>
      {take.readWords.slice(first, last + 1).map((word, i) => (
        <span
          key={first + i}
          style={{
            color: first + i === now ? CLAY_ON_BLACK : undefined,
            opacity: first + i > now ? 0.45 : 1,
          }}
        >
          {word.text}{" "}
        </span>
      ))}
    </BigLine>
  );
};

const FALL_AT_MS = 900;
const FALL_GAP_MS = 250;
const FALL_MS = 400;

/** What was really said. The words Aedo leaves out fall off the line. */
const Said: React.FC<{ take: TakeB; ms: number }> = ({ take, ms }) => {
  const stop = take.spoken.findIndex((w) => /[.?!]$/.test(w.text));
  const words = take.spoken.slice(0, stop + 1);
  const falls = words.flatMap((w, i) => (w.dropped ? i : []));
  return (
    <BigLine x={120} y={748} size={84}>
      {words.map((word, i) => {
        const order = falls.indexOf(i);
        const part =
          order < 0
            ? 0
            : Math.min(
                1,
                Math.max(0, (ms - FALL_AT_MS - order * FALL_GAP_MS) / FALL_MS),
              );
        return (
          <span key={i}>
            <span
              data-leaving={part > 0 || undefined}
              style={{
                display: "inline-block",
                color: part > 0 ? BLACK : undefined,
                transform: `translateY(${60 * part ** 2}px) rotate(${(order % 2 ? -8 : 9) * part}deg)`,
                opacity: 1 - Math.max(0, part - 0.6) / 0.4,
              }}
            >
              {i === stop ? word.text.replace(/[.?!]$/, "…") : word.text}
            </span>{" "}
          </span>
        );
      })}
    </BigLine>
  );
};

/** The end card's line, selected from its start. */
const Closing: React.FC<{ text: string; part: number }> = ({ text, part }) => {
  const end = Math.round(text.length * part);
  return (
    <>
      <span style={{ background: SELECTION, color: BLACK, padding: "10px 0" }}>
        {text.slice(0, end)}
      </span>
      {text.slice(end)}
    </>
  );
};

/** What Aedo's pill was showing, that long after the keys went down. */
function dictationAt(take: TakeB, ms: number): PillState {
  const words = take.live.findLast((l) => l.atMs <= ms);
  const text = {
    committed: words?.committed ?? "",
    tentative: words?.tentative ?? "",
  };
  if (ms >= take.releaseMs) {
    return {
      mode: "working",
      kind: take.workingKind,
      ...text,
      sinceMs: ms - take.releaseMs,
    };
  }
  const firstWords = take.live[0]?.atMs ?? Infinity;
  return {
    mode: "live",
    ...text,
    bars: take.bars.findLast((b) => b.atMs <= ms)?.bars ?? Array(9).fill(0),
    elapsedS: Math.floor(ms / 1000),
    openness: Math.min(1, Math.max(0, (ms - firstWords) / OPEN_MS)),
    sinceMs: ms,
  };
}

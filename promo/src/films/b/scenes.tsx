import { AppPill } from "../../app/AppPill";
import type { PillState } from "../../app/backend";
import { BigLine, Label, lineWidth } from "../../kit/BigLine";
import { BLACK, CLAY, CLAY_ON_BLACK, SELECTION, SERIF } from "../../kit/brand";
import { EndCard } from "../../kit/EndCard";
import { Ground } from "../../kit/Ground";
import { keyCentres, Keycaps } from "../../kit/Keycaps";
import { Mark } from "../../kit/Logo";
import { MailWindow, samSelectedTo } from "../../kit/MailWindow";
import {
  between,
  easeInOut,
  easeOut,
  slideIn,
  type Move,
} from "../../kit/motion";
import { Pointer } from "../../kit/Pointer";
import { Strings, type Pluck } from "../../kit/Strings";
import type { TakeB } from "../../takes/types";
import type { SceneProps } from "../a/scenes";
import { beatsB, FALL_MS } from "./beats";
import { dictationAt } from "./dictation";
import { LINES_B, type ShotIdB } from "./timeline";

const READ_KEYS = ["Alt", "Win"];
const TALK_KEYS = ["Ctrl", "Win"];
const KEY = 140;
const KEYS_Y = 857;
const READ_KEYS_X = 1800 - 2 * KEY - 22;
const TALK_KEYS_X = 120;

/** The message stays at the top. Under it, the film speaks. */
const CAPTION_Y = 396;
const PILL_BOTTOM = 770;
const LINE_SIZE = 165;

/** The drag that selects Sam's message. */
const BEFORE_SAM = { x: 304, y: 184 };
const AFTER_SAM = { x: 1094, y: 278 };
/** Over the email, clear of every string. */
const MARK = { x: 866, y: 26, height: 58 };
/** The end card's line: the pointer comes up to its start and drags along it. */
const CLOSING_LINE = { x: 260, toX: 1722, y: 506 };
const POINTER_FROM = { x: 640, y: 1130 };
/** Your reply opens under Sam's message. */
const REPLY_OPENS_MS = 260;

/** Big enough for its smallest words to be read on a phone. */
const PILL = 3.36;
/** The live pill's window (src-tauri/src/overlay.rs). */
const LIVE_WIDTH = 400;
const READING_WIDTH = 266;

export const SceneB: React.FC<SceneProps<ShotIdB, TakeB>> = ({
  id,
  ms,
  take,
  width,
  height,
}) => {
  const beats = beatsB(take);
  const frame = { width, height };
  const readKeys = (
    <Keys
      {...frame}
      ms={ms}
      names={READ_KEYS}
      x={READ_KEYS_X}
      move={beats.readKeysMove}
      downAt={beats.readKeys}
      upAt={beats.readTap}
    />
  );
  const talkKeys = (
    <Keys
      {...frame}
      ms={ms}
      names={TALK_KEYS}
      x={TALK_KEYS_X}
      move={beats.talkKeysMove}
      downAt={beats.talkKeys}
      upAt={beats.release}
      hum={ms >= beats.talkKeys[1] && ms < beats.release ? 0.25 : 0}
      released={[
        { string: 0, atMs: beats.release },
        { string: 1, atMs: beats.release + 40 },
      ]}
    />
  );

  const scene = () => {
    switch (id) {
      case "select": {
        const part = easeInOut(between(ms, beats.selectFrom, beats.selectTo));
        const pointer = {
          x: along(BEFORE_SAM.x, AFTER_SAM.x, part),
          y: along(BEFORE_SAM.y, AFTER_SAM.y, part),
        };
        return (
          <>
            {readKeys}
            <MailWindow
              sam={take.samText}
              selected={
                part === 1
                  ? take.samText.length
                  : samSelectedTo(take.samText, pointer.x, pointer.y)
              }
            />
            {ms >= beats.readTap && (
              <Reading {...frame} sinceMs={ms - beats.readTap} />
            )}
            <Pointer {...pointer} />
          </>
        );
      }
      case "read":
        return (
          <>
            {readKeys}
            <Caption take={take} ms={ms - beats.readVoice} />
            <MailWindow sam={take.samText} selected={take.samText.length} />
            {ms < beats.readEnd && (
              <Reading {...frame} sinceMs={ms - beats.readTap} />
            )}
            <Pointer {...AFTER_SAM} />
            <Label x={120} y={960}>
              AI voice: Aedo itself, on a laptop with an RTX 5070
            </Label>
          </>
        );
      case "lineRead":
        return (
          <>
            {ms < beats.lineReadEnd && (
              <BigLine x={120} y={610} size={LINE_SIZE}>
                {LINES_B.lineRead}
              </BigLine>
            )}
            {talkKeys}
            <MailWindow sam={take.samText} />
          </>
        );
      case "answer":
      case "working":
        return (
          <>
            {talkKeys}
            <MailWindow
              sam={take.samText}
              reply=""
              open={easeOut(
                between(
                  ms,
                  beats.talkKeys[1],
                  beats.talkKeys[1] + REPLY_OPENS_MS,
                ),
              )}
            />
            <Pill
              {...frame}
              left={width - 120 - (LIVE_WIDTH - 4) * PILL}
              windowWidth={LIVE_WIDTH}
              state={dictationAt(take, ms - beats.talkKeys[1])}
            />
          </>
        );
      case "written":
        return (
          <>
            <Said
              take={take}
              ms={ms}
              falls={beats.falls}
              closed={easeInOut(
                between(ms, beats.closeUp.fromMs, beats.closeUp.toMs),
              )}
            />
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
        const selected = easeInOut(between(ms, beats.dragFrom, beats.dragTo));
        const back = easeInOut(between(ms, beats.pointerBack, beats.dragFrom));
        const away = easeInOut(between(ms, beats.deselect, beats.pointerGone));
        return (
          <>
            {id === "closing" && (
              <Keys
                {...frame}
                ms={ms}
                names={READ_KEYS}
                x={READ_KEYS_X}
                move={beats.closingKeysMove}
                downAt={beats.closingKeys}
                upAt={beats.closingTap}
              />
            )}
            <EndCard
              width={width}
              lang="en"
              signatureMs={ms - beats.signature}
              smallPrint={[
                "Built on Handy (MIT). Shown on a laptop with an RTX 5070.",
              ]}
            >
              <span data-line style={{ fontFamily: SERIF, fontSize: 72 }}>
                <Closing
                  text={take.closingText}
                  part={ms < beats.deselect ? selected : 0}
                />
              </span>
            </EndCard>
            {id === "closing" && away < 1 && (
              <Pointer
                x={
                  along(POINTER_FROM.x, CLOSING_LINE.x, back) +
                  along(0, CLOSING_LINE.toX - CLOSING_LINE.x, selected)
                }
                y={along(POINTER_FROM.y, CLOSING_LINE.y, back - away)}
              />
            )}
            {ms >= beats.closingTap && ms < beats.closingEnd && (
              <Reading
                {...frame}
                bottom={880}
                sinceMs={ms - beats.closingTap}
              />
            )}
          </>
        );
      }
    }
  };
  return (
    <Ground color={groundAt(id, ms >= beats.closingTap)} {...frame}>
      {id !== "card" && id !== "closing" && <Mark {...MARK} />}
      {scene()}
    </Ground>
  );
};

/** Part of the way from one place to another. */
const along = (from: number, to: number, part: number) =>
  from + (to - from) * part;

/** Near-black while text becomes a voice, clay while a voice becomes text. */
function groundAt(id: ShotIdB, closingRead: boolean): string {
  if (id === "select" || id === "read" || id === "lineRead") return BLACK;
  if (closingRead) return BLACK;
  return CLAY;
}

const STRINGS_GO_MS = 300;

/** A shortcut's keys, up from the frame's lower edge and back, and a string for
 *  each one from the moment it goes down. */
const Keys: React.FC<{
  width: number;
  height: number;
  ms: number;
  names: string[];
  x: number;
  move: Move;
  downAt: number[];
  upAt: number;
  hum?: number;
  /** Strings that sound again as the keys come up. */
  released?: Pluck[];
}> = ({
  width,
  height,
  ms,
  names,
  x,
  move,
  downAt,
  upAt,
  hum,
  released = [],
}) => {
  const place = slideIn(ms, move);
  if (place === 0) return null;
  return (
    <>
      <Strings
        {...{ width, height, ms, hum }}
        xs={keyCentres(x, names.length, KEY).filter((_, i) => ms >= downAt[i])}
        toY={KEYS_Y + 14}
        // A string is gone before its key leaves it.
        opacity={1 - between(ms, move.outMs - STRINGS_GO_MS, move.outMs)}
        plucks={[
          ...downAt.map((atMs, string) => ({ string, atMs })),
          ...released,
        ]}
      />
      <Keycaps
        {...{ names, x, ms, downAt, upAt }}
        y={KEYS_Y + (height - KEYS_Y) * (1 - place)}
        size={KEY}
      />
    </>
  );
};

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

const SAID_SIZE = 84;

/** What was really said. The words Aedo leaves out fall off the line. */
const Said: React.FC<{
  take: TakeB;
  ms: number;
  falls: number[];
  /** How far the line has closed over the gaps, 0 to 1. */
  closed: number;
}> = ({ take, ms, falls, closed }) => {
  const stop = take.spoken.findIndex((w) => /[.?!]$/.test(w.text));
  const words = take.spoken.slice(0, stop + 1);
  const dropped = words.flatMap((w, i) => (w.dropped ? i : []));
  return (
    <BigLine x={120} y={748} size={SAID_SIZE}>
      {words.map((word, i) => {
        const order = dropped.indexOf(i);
        const part =
          order < 0 ? 0 : between(ms, falls[order], falls[order] + FALL_MS);
        return (
          <span key={i}>
            <span
              data-leaving={part > 0 || undefined}
              style={{
                display: "inline-block",
                marginRight:
                  order < 0
                    ? 0
                    : -closed * lineWidth(`${word.text} `, SAID_SIZE),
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

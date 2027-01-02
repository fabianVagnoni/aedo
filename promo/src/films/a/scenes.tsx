import type { CSSProperties } from "react";
import type { VoiceNote } from "@/bindings";
import { AppCard, type AppCardProps } from "../../app/AppCard";
import { BigLine, Label } from "../../kit/BigLine";
import { CLAY, SERIF } from "../../kit/brand";
import { ChatWindow } from "../../kit/ChatWindow";
import { Clip, Marks, zoom } from "../../kit/Clip";
import { EndCard } from "../../kit/EndCard";
import { Ground } from "../../kit/Ground";
import { keyCentres, Keycaps } from "../../kit/Keycaps";
import { Mark } from "../../kit/Logo";
import { along, between, easeIn, easeInOut, easeOut } from "../../kit/motion";
import { NoCloud } from "../../kit/NoCloud";
import { Pointer } from "../../kit/Pointer";
import { Reciter, WORD_LETTERS } from "../../kit/Reciter";
import { Strings } from "../../kit/Strings";
import type { Cut } from "../../kit/timing";
import { CARD_PAPER, WHATSAPP } from "../../takes/footage";
import type { TakeA } from "../../takes/types";
import { beatsA } from "./beats";
import { TALL_A, WIDE_A, type LayoutA } from "./layout";
import { LINES_A, NEEDS_A, SMALL_PRINT_A, type ShotIdA } from "./timeline";

export type SceneProps<Id, Take> = {
  id: Id;
  /** From the start of the film. */
  ms: number;
  take: Take;
  cut: Cut;
  width: number;
  height: number;
};

const KEYS = ["Alt", "Win", "V"];

/** The gap the app leaves beside the message (voice_notes/card.rs). */
const CARD_GAP = 8;
/** The app opens the text all at once, upwards. The camera takes this long to
 *  settle on the card's new upper edge. */
const SETTLE_MS = 400;
const STRINGS_GO_MS = 300;
const INTRO_HELD_MS = 140;
/** What the film says beside the real chat comes in this fast. */
const SAY_MS = 180;
/** On the real card, the rest of the words step as far back as on the drawn
 *  one (AppCard.tsx). */
const STEP_BACK = 0.6;

export const SceneA: React.FC<SceneProps<ShotIdA, TakeA>> = ({
  id,
  ms,
  take,
  cut,
  width,
  height,
}) => {
  const beats = beatsA(take, cut);
  const at = height > width ? TALL_A : WIDE_A;
  const frame = { width, height };
  const note = noteAt(take, ms - beats.keys[2]);
  const keyStrings = keyCentres(at.keys.x, KEYS.length, at.keys.size);
  const { card } = at;

  const scene = () => {
    switch (id) {
      case "arrive":
      case "press": {
        // The camera goes to the card, and the chat and the keys drop away.
        const move = between(ms, beats.cameraFrom, beats.cameraTo);
        const near = easeInOut(move);
        const drop = easeIn(move) * (height - at.chat.top);
        const reach = easeInOut(
          between(ms, beats.pointerFrom, beats.pointerTo),
        );
        const { voice } = at.chat;
        return (
          <>
            <Strings
              {...frame}
              xs={keyStrings.filter((_, i) => ms >= beats.keys[i])}
              toY={at.keys.y + 14}
              ms={ms}
              plucks={beats.keys.map((atMs, string) => ({ string, atMs }))}
              opacity={
                1 -
                between(
                  ms,
                  beats.cameraFrom - STRINGS_GO_MS / 2,
                  beats.cameraFrom + STRINGS_GO_MS / 2,
                )
              }
            />
            <div
              style={{
                position: "absolute",
                ...frame,
                top: drop,
              }}
            >
              <ChatWindow
                at={at.chat}
                width={width}
                lengthSecs={take.lengthSecs}
              />
              <Pointer
                x={along(at.pointer.from.x, at.pointer.to.x, reach)}
                y={along(at.pointer.from.y, at.pointer.to.y, reach)}
              />
            </div>
            {id === "arrive" && cut !== "loop" && ms < beats.nowLeaves.toMs && (
              <Broken
                at={at.now}
                style={{
                  opacity:
                    1 -
                    between(ms, beats.nowLeaves.fromMs, beats.nowLeaves.toMs),
                }}
              />
            )}
            <Keycaps
              names={KEYS}
              x={at.keys.x}
              y={at.keys.y + drop}
              size={at.keys.size}
              ms={ms}
              downAt={beats.keys}
            />
            {ms > beats.keys[2] + take.cardMs && (
              <div data-small>
                <Card
                  note={note}
                  x={along(
                    voice.left + voice.width + CARD_GAP * at.smallCard,
                    card.x,
                    near,
                  )}
                  y={along(voice.top + voice.height, card.waitTop, near)}
                  hang={1 - near}
                  scale={along(at.smallCard, card.scale, near)}
                />
              </div>
            )}
          </>
        );
      }
      case "wait":
        return <Card note={note} {...card} y={card.waitTop} />;
      case "land":
        return (
          <Card
            note={note}
            {...card}
            y={along(
              card.waitTop,
              card.landTop,
              easeOut(between(ms, beats.landMs, beats.landMs + SETTLE_MS)),
            )}
          />
        );
      case "end": {
        const part = easeInOut(between(ms, beats.scrollFrom, beats.scrollTo));
        return (
          <Card
            note={note}
            {...card}
            y={along(card.landTop, card.endBottom, part)}
            hang={part}
            scroll={part}
            mark={{
              text: take.answer,
              part: easeInOut(
                between(ms, beats.underlineFrom, beats.underlineTo),
              ),
            }}
          />
        );
      }
      case "reply": {
        const reach = easeInOut(between(ms, beats.toBoxFrom, beats.click));
        const { to } = at.pointer;
        const box = at.inBox ?? to;
        return (
          <>
            {at.intro && (
              <>
                {ms >= beats.send && (
                  <Strings
                    {...frame}
                    xs={keyCentres(at.intro.x, 1, at.intro.size)}
                    toY={at.intro.y + 14}
                    ms={ms}
                    plucks={[{ string: 0, atMs: beats.send }]}
                  />
                )}
                <Keycaps
                  names={["Intro"]}
                  {...at.intro}
                  ms={ms}
                  downAt={[beats.send]}
                  upAt={beats.send + INTRO_HELD_MS}
                />
              </>
            )}
            <ChatWindow
              at={at.chat}
              width={width}
              lengthSecs={take.lengthSecs}
              typed={
                ms < beats.send
                  ? LINES_A.reply.slice(
                      0,
                      beats.typing.filter((atMs) => atMs <= ms).length,
                    )
                  : ""
              }
              sent={ms >= beats.send ? LINES_A.reply : undefined}
            />
            <Pointer
              x={along(to.x, box.x, reach)}
              y={along(to.y, box.y, reach)}
            />
          </>
        );
      }
      case "real": {
        const { real } = at;
        const marked = easeInOut(
          between(ms, beats.realUnderlineFrom, beats.realUnderlineTo),
        );
        const said = {
          opacity: between(ms, beats.realHeard, beats.realHeard + SAY_MS),
        };
        return (
          <>
            <Strings
              {...frame}
              xs={keyStrings.filter((_, i) => ms >= beats.realKeys[i])}
              toY={at.keys.y + 14}
              ms={ms}
              plucks={beats.realKeys.map((atMs, string) => ({ string, atMs }))}
              opacity={
                1 -
                between(
                  ms,
                  beats.realStringsGone - STRINGS_GO_MS,
                  beats.realStringsGone,
                )
              }
            />
            <Keycaps
              names={KEYS}
              {...at.keys}
              ms={ms}
              downAt={beats.realKeys}
              upAt={beats.realKeysUp}
            />
            {ms >= beats.realHeard && (
              <>
                <Broken at={real.heard} style={said} />
                <Label {...real.label} style={said}>
                  {real.label.lines.map((line) => (
                    <div key={line}>{line}</div>
                  ))}
                </Label>
              </>
            )}
            {ms >= beats.realText && <Broken at={real.written} />}
            <Clip
              clip={WHATSAPP}
              ms={ms - beats.realFrom}
              view={zoom(
                real.from,
                real.to,
                easeInOut(
                  between(ms, beats.realCameraFrom, beats.realCameraTo),
                ),
              )}
              style={real.window}
            >
              <Marks
                {...WHATSAPP.marks}
                clip={WHATSAPP}
                part={marked}
                back={STEP_BACK * marked}
                paper={CARD_PAPER}
                color={CLAY}
              />
            </Clip>
          </>
        );
      }
      case "line": {
        const notes = beats.slowNotes.filter((atMs) => atMs <= ms).length;
        return (
          <>
            <Reciter
              x={at.reciterX}
              {...{ height }}
              letters={(notes * WORD_LETTERS) / beats.slowNotes.length}
            />
            <BigLine {...at.motto} style={{ lineHeight: 1.1 }}>
              No lo escuches.
              <br />
              Léelo.
            </BigLine>
          </>
        );
      }
      case "safe":
        return (
          <>
            <NoCloud
              {...at.safe.cloud}
              ground={CLAY}
              sinceMs={ms - beats.cloudCut}
            />
            <Broken at={at.safe.local} />
            {at.safe.rest && ms >= beats.localSecond && (
              <Broken at={at.safe.rest} />
            )}
          </>
        );
      case "card":
        return (
          <EndCard
            width={width}
            lang="es"
            at={at.end}
            signatureMs={ms - beats.signature}
            // The tall card's small print is big enough on a phone.
            needs={cut === "tall" ? undefined : NEEDS_A}
            smallPrint={SMALL_PRINT_A[cut === "tall" ? "tall" : "film"]}
          >
            {cut === "tall" ? (
              <div data-line style={{ fontFamily: SERIF, fontSize: 70 }}>
                Gratis. Todo ocurre
                <br />
                en tu ordenador.
              </div>
            ) : (
              <span data-line style={{ fontSize: 50 }}>
                También escribe lo que dictas y te lee lo que seleccionas.
              </span>
            )}
          </EndCard>
        );
    }
  };
  return (
    <Ground color={CLAY} {...frame}>
      {id !== "card" && <Mark {...at.mark} />}
      {scene()}
    </Ground>
  );
};

/** The film speaking, over as many lines as the layout gives it. */
const Broken: React.FC<{ at: LayoutA["now"]; style?: CSSProperties }> = ({
  at: { lines, ...place },
  style,
}) => (
  <BigLine {...place} style={style}>
    {lines.map((line) => (
      <div key={line}>{line}</div>
    ))}
  </BigLine>
);

/** Aedo's card. `y` is its upper edge when `hang` is 0 and its lower edge when
 *  it is 1, however tall the message makes it. */
const Card: React.FC<{
  note: VoiceNote;
  x: number;
  y: number;
  hang?: number;
  scale: number;
  scroll?: number;
  mark?: AppCardProps["mark"];
}> = ({ note, x, y, hang = 0, scale, scroll = 0, mark }) => (
  <div
    style={{
      position: "absolute",
      left: x,
      top: y,
      transform: `translateY(${-100 * scale * hang}%)`,
    }}
  >
    <AppCard lang="es" {...{ note, scale, scroll, mark }} />
  </div>
);

/** What Aedo's card was showing, that long after the keys went down. */
function noteAt(take: TakeA, sinceKeysMs: number): VoiceNote {
  const started = take.progress.length && sinceKeysMs >= take.progress[0].atMs;
  const done = sinceKeysMs >= take.waitMs;
  return {
    id: 1,
    app: "whatsapp",
    kind: "voice_note",
    length_secs: take.lengthSecs,
    state: done
      ? { state: "done" }
      : started
        ? { state: "transcribing", percent: percentAt(take, sinceKeysMs) }
        : { state: "saving" },
    text: done ? take.text : null,
    description: null,
    describe: "none",
    tip: false,
  };
}

/** The bar takes 300 ms to each new value (VoiceNoteCard.tsx). */
const BAR_MS = 300;

function percentAt({ progress }: TakeA, ms: number): number {
  const i = progress.findLastIndex((p) => p.atMs <= ms);
  const before = progress[i - 1]?.percent ?? progress[i].percent;
  const part = Math.min(1, (ms - progress[i].atMs) / BAR_MS);
  return before + (progress[i].percent - before) * easeInOut(part);
}

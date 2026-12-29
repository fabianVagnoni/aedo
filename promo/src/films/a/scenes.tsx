import type { VoiceNote } from "@/bindings";
import { AppCard } from "../../app/AppCard";
import { BigLine, Label } from "../../kit/BigLine";
import { CLAY } from "../../kit/brand";
import { ChatWindow, VOICE } from "../../kit/ChatWindow";
import { EndCard } from "../../kit/EndCard";
import { Ground } from "../../kit/Ground";
import { keyCentres, Keycaps } from "../../kit/Keycaps";
import { Pointer } from "../../kit/Pointer";
import { Reciter, WORD_LETTERS } from "../../kit/Reciter";
import { Strings } from "../../kit/Strings";
import type { TakeA } from "../../takes/types";
import { beatsA } from "./beats";
import { LINES_A, type ShotIdA } from "./timeline";

export type SceneProps<Id, Take> = {
  id: Id;
  /** From the start of the film. */
  ms: number;
  take: Take;
  width: number;
  height: number;
};

const KEYS = ["Alt", "Win", "V"];
const KEYS_AT = { x: 80, y: 850 };
const KEY_STRINGS = keyCentres(KEYS_AT.x, KEYS.length);
const LINE_STRINGS = [1620, 1716, 1812];

/** Beside the message, and big enough to see what it is. */
const SMALL_CARD = 1.8;
/** Big enough to read on a phone. */
const BIG_CARD = 4.4;
const BIG_CARD_LEFT = 168;
/** From the last key to the card. */
const CARD_OPENS_MS = 120;
/** The gap the app leaves beside the message (voice_notes/card.rs). */
const CARD_GAP = 8;

export const SceneA: React.FC<SceneProps<ShotIdA, TakeA>> = ({
  id,
  ms,
  take,
  width,
  height,
}) => {
  const beats = beatsA(take);
  const frame = { width, height };
  const note = noteAt(take, ms - beats.keys[2]);

  const scene = () => {
    switch (id) {
      case "arrive":
      case "press":
        return (
          <>
            <Strings
              {...frame}
              xs={KEY_STRINGS.filter((_, i) => ms >= beats.keys[i])}
              toY={KEYS_AT.y + 14}
              ms={ms}
              plucks={beats.keys.map((atMs, string) => ({ string, atMs }))}
            />
            {id === "arrive" && (
              <BigLine x={80} y={140} size={98}>
                Ahora
                <br />
                no puedes
                <br />
                escucharlo.
              </BigLine>
            )}
            <ChatWindow {...frame} />
            {ms > beats.keys[2] + CARD_OPENS_MS && (
              <div
                data-small
                style={{
                  position: "absolute",
                  left: VOICE.left + VOICE.width + CARD_GAP * SMALL_CARD,
                  bottom: height - VOICE.top - VOICE.height,
                }}
              >
                <AppCard
                  note={note}
                  lang="es"
                  scale={SMALL_CARD}
                  scroll={0}
                  anchor="bottom"
                />
              </div>
            )}
            <Pointer x={780} y={672} />
            <Keycaps names={KEYS} {...KEYS_AT} ms={ms} downAt={beats.keys} />
          </>
        );
      case "wait":
        return (
          <>
            <BigCard bottom={760} height={height} note={note} scroll={0} />
            <Label x={BIG_CARD_LEFT} y={950}>
              En tiempo real, portátil con RTX 5070
            </Label>
          </>
        );
      case "land":
        return (
          <BigCard
            bottom={84 + 360 * BIG_CARD}
            {...{ height, note }}
            scroll={0}
          />
        );
      case "end":
        return (
          <BigCard
            bottom={894}
            {...{ height, note }}
            scroll={easeInOut(
              (ms - beats.scrollFrom) / (beats.scrollTo - beats.scrollFrom),
            )}
            underline={easeInOut(
              (ms - beats.underlineFrom) /
                (beats.underlineTo - beats.underlineFrom),
            )}
          />
        );
      case "reply":
        return (
          <>
            <Strings
              {...frame}
              xs={KEY_STRINGS}
              ms={ms}
              plucks={[{ string: 2, atMs: beats.send }]}
            />
            <ChatWindow
              {...frame}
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
          </>
        );
      case "line": {
        const notes = beats.slowNotes.filter((atMs) => atMs <= ms).length;
        return (
          <>
            <Reciter
              x={50}
              {...{ height }}
              letters={(notes * WORD_LETTERS) / beats.slowNotes.length}
            />
            <BigLine x={780} y={440} size={148} style={{ lineHeight: 1.1 }}>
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
            <Strings
              {...frame}
              xs={LINE_STRINGS}
              ms={ms}
              pull={30}
              plucks={[{ string: 2, atMs: beats.lastString }]}
            />
            <BigLine x={120} y={318} size={128} style={{ lineHeight: 1.16 }}>
              Gratis. Sin cuenta.
              <br />
              Todo ocurre
              <br />
              en tu ordenador.
            </BigLine>
          </>
        );
      case "card":
        return (
          <EndCard
            width={width}
            lang="es"
            top={176}
            signatureMs={ms - beats.signature}
            smallPrint={[
              "Mensajes de WhatsApp Web, en Chrome y Edge.",
              "Basado en Handy (MIT). Sin relación con WhatsApp ni Meta.",
            ]}
          >
            <span data-line style={{ fontSize: 50 }}>
              También escribe lo que dices y lee lo que seleccionas.
            </span>
          </EndCard>
        );
    }
  };
  return (
    <Ground color={CLAY} {...frame}>
      {scene()}
    </Ground>
  );
};

const BigCard: React.FC<{
  bottom: number;
  height: number;
  note: VoiceNote;
  scroll: number;
  underline?: number;
}> = ({ bottom, height, note, scroll, underline }) => (
  <div
    style={{
      position: "absolute",
      left: BIG_CARD_LEFT,
      bottom: height - bottom,
    }}
  >
    <AppCard
      note={note}
      lang="es"
      scale={BIG_CARD}
      scroll={scroll}
      underline={underline}
      anchor="bottom"
    />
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

function easeInOut(part: number): number {
  const t = Math.min(1, Math.max(0, part));
  return t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2;
}

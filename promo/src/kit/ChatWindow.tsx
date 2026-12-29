import type { ReactNode } from "react";
import { formatLength } from "@/voicenote/voiceNote";
import { CLAY, HAIRLINE, INK_2, IVORY, SAND } from "./brand";

type Box = { left: number; top: number; width: number; height: number };

/** In frame px. The chat runs off the frame's right edge, and Aedo's card opens
 *  beside the voice message. */
export type ChatLayout = {
  left: number;
  top: number;
  bottom: number;
  voice: Box;
  /** Bars in the voice message. */
  bars: number;
  /** Of the messages you sent. */
  textSize: number;
  replyBox: Box | null;
};

/** From the chat's left edge to what is in it. */
const INSET = 44;
/** From the frame's right edge to the messages you sent. */
const RIGHT = 50;

/** A chat that belongs to nobody: no brand, no brand's colours. */
export const ChatWindow: React.FC<{
  at: ChatLayout;
  width: number;
  /** How long the voice message is. */
  lengthSecs: number;
  /** What is typed in the box so far, and what has been sent. */
  typed?: string;
  sent?: string;
}> = ({ at, width, lengthSecs, typed = "", sent }) => (
  <>
    <div
      style={{
        position: "absolute",
        left: at.left,
        top: at.top,
        width: width - at.left + 40,
        height: at.bottom - at.top,
        background: IVORY,
        borderRadius: 22,
      }}
    />
    <div
      style={{
        position: "absolute",
        left: at.left,
        top: at.top + 112,
        width: width - at.left,
        height: 2,
        background: HAIRLINE,
      }}
    />
    <div
      data-small
      style={{
        position: "absolute",
        left: at.left + INSET,
        top: at.top + 22,
        display: "flex",
        alignItems: "center",
        gap: 22,
        fontSize: 38,
        fontWeight: 600,
      }}
    >
      <span
        style={{
          width: 68,
          height: 68,
          borderRadius: "50%",
          background: "#cfc6bb",
          display: "grid",
          placeItems: "center",
          fontSize: 32,
        }}
      >
        M
      </span>
      Marta
    </div>

    <Sent y={at.top + 180} clock="13:40" size={at.textSize}>
      ¿A qué hora era la cena?
    </Sent>
    <VoiceMessage at={at.voice} bars={at.bars} {...{ lengthSecs }} />
    {sent && (
      <Sent y={at.voice.top + 226} clock="13:44" size={at.textSize}>
        {sent}
      </Sent>
    )}

    {at.replyBox && (
      <div
        data-small={typed ? undefined : true}
        style={{
          position: "absolute",
          ...at.replyBox,
          border: `2px solid ${HAIRLINE}`,
          borderRadius: 46,
          background: "#fff",
          padding: "0 38px",
          display: "flex",
          alignItems: "center",
          fontSize: typed ? 44 : 36,
          color: typed ? undefined : INK_2,
        }}
      >
        {typed || "Escribe un mensaje"}
      </div>
    )}
  </>
);

const Sent: React.FC<{
  y: number;
  clock: string;
  size: number;
  children: ReactNode;
}> = ({ y, clock, size, children }) => (
  <div
    style={{
      position: "absolute",
      top: y,
      right: RIGHT,
      display: "flex",
      flexDirection: "column",
      alignItems: "flex-end",
    }}
  >
    <div
      data-line
      style={{
        background: SAND,
        borderRadius: "26px 26px 6px 26px",
        padding: "16px 32px 20px",
        fontSize: size,
        lineHeight: 1.25,
        whiteSpace: "nowrap",
      }}
    >
      {children}
    </div>
    <div data-small style={{ fontSize: 28, color: INK_2, marginTop: 10 }}>
      {clock}
    </div>
  </div>
);

const VoiceMessage: React.FC<{
  at: Box;
  bars: number;
  lengthSecs: number;
}> = ({ at, bars, lengthSecs }) => (
  <>
    <div
      style={{
        position: "absolute",
        ...at,
        background: "#fff",
        border: `2px solid ${HAIRLINE}`,
        borderRadius: "26px 26px 26px 6px",
        display: "flex",
        alignItems: "center",
        gap: 24,
        padding: "0 30px",
      }}
    >
      <svg width="50" height="58" viewBox="0 0 23 26">
        <path
          d="M2.5 2.5l18 10.5-18 10.5z"
          fill="#5c5955"
          stroke="#5c5955"
          strokeWidth="3"
          strokeLinejoin="round"
        />
      </svg>
      <div style={{ flex: 1, display: "flex", alignItems: "center", gap: 4.5 }}>
        {Array.from({ length: bars }, (_, i) => (
          <i
            key={i}
            style={{
              width: 5,
              borderRadius: 3,
              background: "#8d8a86",
              height: 10 + Math.abs(Math.sin(i * 1.7) * Math.cos(i * 0.6)) * 74,
            }}
          />
        ))}
      </div>
      <span
        data-line
        style={{ fontSize: 42, fontVariantNumeric: "tabular-nums" }}
      >
        {formatLength(lengthSecs)}
      </span>
    </div>
    <div
      data-small
      style={{
        position: "absolute",
        left: at.left + 6,
        top: at.top + at.height + 10,
        fontSize: 28,
        color: INK_2,
        display: "flex",
        alignItems: "center",
        gap: 12,
      }}
    >
      13:42
      {/* Not played yet. */}
      <i
        style={{ width: 14, height: 14, borderRadius: "50%", background: CLAY }}
      />
    </div>
  </>
);

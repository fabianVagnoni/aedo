import type { ReactNode } from "react";
import { HAIRLINE, IVORY, SANS, SELECTION } from "./brand";
import { charsTo } from "./selection";
import { textWidth } from "./text";

export const MAIL = { left: 120, top: 110, width: 1680 };
/** One message, from the window's top or from the line under the last one. */
const PART = 224;
/** The words of a message, inside its part. */
const TEXT = { left: 184, top: 32, width: 1440, size: 57, lineHeight: 80 };

/** How much of Sam's message a drag has selected when it gets to x, y. */
export const samSelectedTo = (sam: string, x: number, y: number) =>
  charsTo(sam, x - MAIL.left - TEXT.left, y - MAIL.top - TEXT.top, {
    width: TEXT.width,
    lineHeight: TEXT.lineHeight,
    widthOf: (text) => textWidth(text, `${TEXT.size}px ${SANS}`),
  });

/** An email and, once you answer, your reply under it. Sam's half is the same
 *  pixels in every shot. */
export const MailWindow: React.FC<{
  sam: string;
  /** How many of its characters are selected. */
  selected?: number;
  /** Undefined until the reply is open. */
  reply?: string;
  /** How far the reply has opened, 0 to 1. */
  open?: number;
}> = ({ sam, selected = 0, reply, open = 1 }) => (
  <div
    style={{
      position: "absolute",
      ...MAIL,
      height: PART * (reply === undefined ? 1 : 1 + open),
      background: IVORY,
      borderRadius: 22,
      overflow: "hidden",
    }}
  >
    <Message from="Sam" initial="S" tint="#cfc6bb" y={0}>
      <Selectable text={sam} chars={selected} />
    </Message>
    {reply !== undefined && (
      <>
        <div
          style={{
            position: "absolute",
            top: PART - 1,
            width: "100%",
            height: 2,
            background: HAIRLINE,
          }}
        />
        <Message from="You" initial="Y" tint="#ead9cb" y={PART}>
          {reply}
        </Message>
      </>
    )}
  </div>
);

const Message: React.FC<{
  from: string;
  initial: string;
  tint: string;
  y: number;
  children: ReactNode;
}> = ({ from, initial, tint, y, children }) => (
  <>
    <div
      data-small
      style={{
        position: "absolute",
        left: 44,
        top: y + 40,
        width: 96,
        textAlign: "center",
        fontSize: 30,
        lineHeight: "40px",
        fontWeight: 600,
      }}
    >
      <span
        style={{
          width: 96,
          height: 96,
          borderRadius: "50%",
          background: tint,
          display: "grid",
          placeItems: "center",
          fontSize: 44,
          marginBottom: 6,
        }}
      >
        {initial}
      </span>
      {from}
    </div>
    <div
      data-line
      style={{
        position: "absolute",
        left: TEXT.left,
        top: y + TEXT.top,
        width: TEXT.width,
        fontSize: TEXT.size,
        lineHeight: `${TEXT.lineHeight}px`,
      }}
    >
      {children}
    </div>
  </>
);

/** Text with its first characters selected, as a browser draws it. */
const Selectable: React.FC<{ text: string; chars: number }> = ({
  text,
  chars,
}) => (
  <>
    <span style={{ background: SELECTION, padding: "2px 0" }}>
      {text.slice(0, chars)}
    </span>
    {text.slice(chars)}
  </>
);

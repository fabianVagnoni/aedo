import type { ReactNode } from "react";
import { HAIRLINE, IVORY, SANS, SELECTION } from "./brand";
import { charsTo } from "./selection";
import { textWidth } from "./text";

/** In frame px. */
export type MailLayout = {
  left: number;
  top: number;
  width: number;
  /** One message's height. */
  part: number;
  /** Inside a message: how far in the sender is, and where the words are. */
  avatar: number;
  text: {
    left: number;
    top: number;
    width: number;
    size: number;
    lineHeight: number;
  };
};

/** How much of Sam's message a drag has selected when it gets to x, y. */
export const samSelectedTo = (
  { left, top, text }: MailLayout,
  sam: string,
  x: number,
  y: number,
) =>
  charsTo(sam, x - left - text.left, y - top - text.top, {
    width: text.width,
    lineHeight: text.lineHeight,
    widthOf: (words) => textWidth(words, `${text.size}px ${SANS}`),
  });

/** An email and, once you answer, your reply under it. Sam's half is the same
 *  pixels in every shot. */
export const MailWindow: React.FC<{
  at: MailLayout;
  sam: string;
  /** How many of its characters are selected. */
  selected?: number;
  /** Undefined until the reply is open. */
  reply?: string;
  /** How far the reply has opened, 0 to 1. */
  open?: number;
}> = ({ at, sam, selected = 0, reply, open = 1 }) => (
  <div
    style={{
      position: "absolute",
      left: at.left,
      top: at.top,
      width: at.width,
      height: at.part * (reply === undefined ? 1 : 1 + open),
      background: IVORY,
      borderRadius: 22,
      overflow: "hidden",
    }}
  >
    <Message at={at} from="Sam" initial="S" tint="#cfc6bb" y={0}>
      <Selectable text={sam} chars={selected} />
    </Message>
    {reply !== undefined && (
      <>
        <div
          style={{
            position: "absolute",
            top: at.part - 1,
            width: "100%",
            height: 2,
            background: HAIRLINE,
          }}
        />
        <Message at={at} from="You" initial="Y" tint="#ead9cb" y={at.part}>
          {reply}
        </Message>
      </>
    )}
  </div>
);

const Message: React.FC<{
  at: MailLayout;
  from: string;
  initial: string;
  tint: string;
  y: number;
  children: ReactNode;
}> = ({ at: { avatar, text }, from, initial, tint, y, children }) => (
  <>
    <div
      data-small
      style={{
        position: "absolute",
        left: avatar,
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
        left: text.left,
        top: y + text.top,
        width: text.width,
        fontSize: text.size,
        lineHeight: `${text.lineHeight}px`,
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

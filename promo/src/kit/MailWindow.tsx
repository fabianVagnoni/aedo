import type { ReactNode } from "react";
import { HAIRLINE, IVORY, SELECTION } from "./brand";

export const MAIL = { left: 120, top: 110, width: 1680 };
/** One message, from the window's top or from the line under the last one. */
const PART = 224;

/** An email and, once you answer, your reply under it. Sam's half is the same
 *  pixels in every shot. */
export const MailWindow: React.FC<{
  sam: string;
  /** How much of it is selected, 0 to 1. */
  selected?: number;
  /** Undefined until the reply is open. */
  reply?: string;
}> = ({ sam, selected = 0, reply }) => (
  <div
    style={{
      position: "absolute",
      ...MAIL,
      height: reply === undefined ? PART : PART * 2,
      background: IVORY,
      borderRadius: 22,
      overflow: "hidden",
    }}
  >
    <Message from="Sam" initial="S" tint="#cfc6bb" y={0}>
      <Selectable text={sam} part={selected} />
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
        left: 184,
        top: y + 32,
        width: 1440,
        fontSize: 57,
        lineHeight: "80px",
      }}
    >
      {children}
    </div>
  </>
);

/** Text with its first part selected, as a browser draws it. */
export const Selectable: React.FC<{ text: string; part: number }> = ({
  text,
  part,
}) => {
  const end = Math.round(text.length * part);
  return (
    <>
      <span style={{ background: SELECTION, padding: "2px 0" }}>
        {text.slice(0, end)}
      </span>
      {text.slice(end)}
    </>
  );
};

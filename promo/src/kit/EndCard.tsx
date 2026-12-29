import type { ReactNode } from "react";
import { IVORY } from "./brand";
import { Lyre, Wordmark } from "./Logo";

const URL = "fabianvagnoni.github.io/aedo";
/** The one thing to know before going there. */
const PLATFORM = { en: "For Windows, at", es: "Para Windows, en" };

/** Where the logo starts, in frame px, and under that how far down the line and
 *  the address and what it needs are. `broken` puts the address on a line of its own. */
export type EndCardLayout = {
  top: number;
  line: number;
  address: number;
  needs?: number;
  smallPrint: number;
  broken: boolean;
};

/** The one centred frame: the logo, a line, the address, the small print. */
export const EndCard: React.FC<{
  width: number;
  lang: "en" | "es";
  children: ReactNode;
  /** What has to be true for the viewer, too important for the small print. */
  needs?: string;
  smallPrint: string[];
  at: EndCardLayout;
  /** Since the three closing notes started. */
  signatureMs?: number;
}> = ({ width, lang, children, needs, smallPrint, at, signatureMs }) => {
  const middle = width / 2;
  const { top } = at;
  return (
    <>
      <Lyre {...{ signatureMs }} x={middle - 432} y={top + 16} size={236} />
      <Wordmark x={middle - 128} y={top} width={560} />
      <Centred y={top + at.line} width={width}>
        {children}
      </Centred>
      <Centred y={top + at.address} width={width}>
        <span data-line style={{ fontSize: 54 }}>
          {PLATFORM[lang]}
          {at.broken ? <br /> : " "}
          <b style={{ fontWeight: 600 }}>{URL}</b>
        </span>
      </Centred>
      {needs && at.needs !== undefined && (
        <Centred y={top + at.needs} width={width}>
          <span data-line style={{ fontSize: 42 }}>
            {needs}
          </span>
        </Centred>
      )}
      <Centred y={at.smallPrint} width={width}>
        <div data-small style={{ fontSize: 30, lineHeight: 1.55 }}>
          {smallPrint.map((line) => (
            <div key={line}>{line}</div>
          ))}
        </div>
      </Centred>
    </>
  );
};

const Centred: React.FC<{ y: number; width: number; children: ReactNode }> = ({
  y,
  width,
  children,
}) => (
  <div
    style={{
      position: "absolute",
      top: y,
      left: 0,
      width,
      textAlign: "center",
      whiteSpace: "nowrap",
      color: IVORY,
      lineHeight: 1.3,
    }}
  >
    {children}
  </div>
);

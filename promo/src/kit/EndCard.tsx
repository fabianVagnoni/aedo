import type { ReactNode } from "react";
import { IVORY } from "./brand";
import { Lyre, Wordmark } from "./Logo";

const URL = "fabianvagnoni.github.io/aedo";

/** The one centred frame: the logo, a line, the address, the small print. */
export const EndCard: React.FC<{
  width: number;
  children: ReactNode;
  smallPrint: string[];
  /** How far down the logo starts. */
  top?: number;
}> = ({ width, children, smallPrint, top = 112 }) => {
  const middle = width / 2;
  return (
    <>
      <Lyre x={middle - 432} y={top + 16} size={236} />
      <Wordmark x={middle - 128} y={top} width={560} />
      <Centred y={top + 318} width={width}>
        {children}
      </Centred>
      <Centred y={top + 468} width={width}>
        <span data-line style={{ fontSize: 60, fontWeight: 600 }}>
          {URL}
        </span>
      </Centred>
      <Centred y={924} width={width}>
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

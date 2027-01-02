import type { CSSProperties, ReactNode } from "react";
import { IVORY, SERIF } from "./brand";
import { textWidth } from "./text";

const TIGHTER_EM = -0.01;

/** How wide a BigLine's text is, in px. */
export function lineWidth(text: string, size: number): number {
  return (
    textWidth(text, `${size}px ${SERIF}`) + text.length * TIGHTER_EM * size
  );
}

/** The film speaking: large, in Palatino. */
export const BigLine: React.FC<{
  x: number;
  y: number;
  size: number;
  children: ReactNode;
  style?: CSSProperties;
}> = ({ x, y, size, children, style }) => (
  <div
    data-line
    style={{
      position: "absolute",
      left: x,
      top: y,
      fontFamily: SERIF,
      fontSize: size,
      lineHeight: 1.06,
      letterSpacing: `${TIGHTER_EM}em`,
      whiteSpace: "nowrap",
      color: IVORY,
      ...style,
    }}
  >
    {children}
  </div>
);

/** A fact about how the film was made. */
export const Label: React.FC<{
  x: number;
  y: number;
  size?: number;
  children: ReactNode;
  style?: CSSProperties;
}> = ({ x, y, size = 40, children, style }) => (
  <div
    data-line
    style={{
      position: "absolute",
      left: x,
      top: y,
      fontSize: size,
      lineHeight: 1.2,
      whiteSpace: "nowrap",
      color: IVORY,
      ...style,
    }}
  >
    {children}
  </div>
);

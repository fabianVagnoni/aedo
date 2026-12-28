import type { CSSProperties, ReactNode } from "react";
import { IVORY, SERIF } from "./brand";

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
      letterSpacing: "-0.01em",
      whiteSpace: "nowrap",
      color: IVORY,
      ...style,
    }}
  >
    {children}
  </div>
);

/** A fact about how the film was made. */
export const Label: React.FC<{ x: number; y: number; children: ReactNode }> = ({
  x,
  y,
  children,
}) => (
  <div
    data-line
    style={{
      position: "absolute",
      left: x,
      top: y,
      fontSize: 40,
      lineHeight: 1.2,
      whiteSpace: "nowrap",
      color: IVORY,
    }}
  >
    {children}
  </div>
);

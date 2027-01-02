import type { ReactNode } from "react";
import { INK, SANS } from "./brand";

/** The whole frame, in one flat colour. */
export const Ground: React.FC<{
  color: string;
  width: number;
  height: number;
  children: ReactNode;
}> = ({ color, width, height, children }) => (
  <div
    style={{
      position: "absolute",
      width,
      height,
      overflow: "hidden",
      background: color,
      color: INK,
      fontFamily: SANS,
    }}
  >
    {children}
  </div>
);

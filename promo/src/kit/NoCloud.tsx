import { IVORY } from "./brand";
import { between, easeOut } from "./motion";
import { swing } from "./Strings";

/** Drawn 100 wide and 68 high. */
const CLOUD =
  "M22 65A18 18 0 0 1 20.3 29.1A26 26 0 0 1 70.9 25.7A20 20 0 0 1 76 65Z";
const SLASH = { from: { x: 16, y: 3 }, to: { x: 83, y: 73 } };
const LINE = 3;
/** The space the string leaves around itself. */
const CLEAR = 10;
const DRAW_MS = 160;
const PULL = 5;
const FADED = 0.5;

/** A cloud, struck out by a string that goes on ringing. */
export const NoCloud: React.FC<{
  x: number;
  y: number;
  width: number;
  /** What it is drawn on. */
  ground: string;
  /** Since the string crossed it. */
  sinceMs: number;
}> = ({ x, y, width, ground, sinceMs }) => {
  const part = easeOut(between(sinceMs, 0, DRAW_MS));
  const { from, to } = SLASH;
  const end = {
    x: from.x + (to.x - from.x) * part,
    y: from.y + (to.y - from.y) * part,
  };
  // It swings across itself: along the other diagonal.
  const swung = PULL * swing(sinceMs).now * part;
  const middle = {
    x: (from.x + end.x) / 2 + swung,
    y: (from.y + end.y) / 2 - swung,
  };
  const string = `M${from.x} ${from.y}Q${middle.x} ${middle.y} ${end.x} ${end.y}`;
  return (
    <svg
      width={width}
      height={width * 0.76}
      viewBox="0 0 100 76"
      fill="none"
      strokeLinecap="round"
      strokeLinejoin="round"
      style={{ position: "absolute", left: x, top: y }}
    >
      <path
        d={CLOUD}
        stroke={IVORY}
        strokeWidth={LINE}
        opacity={1 - (1 - FADED) * part}
      />
      {part > 0 && (
        <>
          <path d={string} stroke={ground} strokeWidth={CLEAR} />
          <path d={string} stroke={IVORY} strokeWidth={LINE} />
        </>
      )}
    </svg>
  );
};

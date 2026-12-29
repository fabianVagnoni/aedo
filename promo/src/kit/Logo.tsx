import { IVORY } from "./brand";
import { swing, type Pluck } from "./Strings";

// The drawings are the site's (site/es/index.html).

/** The lyre's three strings: where, from, and how long. */
const STRINGS = [
  [25.5, 26, 14],
  [32, 20, 25],
  [38.5, 26, 14],
];
/** How far a plucked one bends, in the drawing's units. */
const BEND = 3.4;

/** The signature's three notes, A, E, E, on the strings that sound them
 *  (gen-sfx.mjs), in ms from its start. */
export const SIGNATURE: Pluck[] = [
  { string: 0, atMs: 0 },
  { string: 2, atMs: 287 },
  { string: 2, atMs: 831 },
];

export const Lyre: React.FC<{
  x: number;
  y: number;
  size: number;
  /** Since the signature started. */
  signatureMs?: number;
}> = ({ x, y, size, signatureMs = -1 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 64 64"
    style={{ position: "absolute", left: x, top: y }}
    fill="none"
    stroke={IVORY}
    strokeWidth={3.6}
    strokeLinecap="round"
    strokeLinejoin="round"
  >
    <path d="M6 11c4-4 11-3 11 5 0 6-4 10-4 17 0 12 8.5 22 19 22s19-10 19-22c0-7-4-11-4-17 0-8 7-9 11-5" />
    {STRINGS.map(([at, top, length], i) => {
      const last = SIGNATURE.findLast(
        (p) => p.string === i && p.atMs <= signatureMs,
      );
      const bend = BEND * swing(last ? signatureMs - last.atMs : -1).now;
      return (
        <path key={at} d={`M${at} ${top}q${bend} ${length / 2} 0 ${length}`} />
      );
    })}
  </svg>
);

const WORDMARK = { x: -4, y: -66, width: 462, height: 170 };

export const Wordmark: React.FC<{ x: number; y: number; width: number }> = ({
  x,
  y,
  width,
}) => (
  <svg
    width={width}
    height={(width * WORDMARK.height) / WORDMARK.width}
    viewBox={Object.values(WORDMARK).join(" ")}
    style={{ position: "absolute", left: x, top: y }}
    fill="none"
    stroke={IVORY}
    strokeWidth={8}
    strokeLinecap="round"
  >
    <circle cx="50" cy="50" r="46" />
    <path d="M96 4V96" />
    <path d="M122 50H214A46 46 0 1 0 203.24 79.57" />
    <circle cx="286" cy="50" r="46" />
    <path d="M332 -62V96" />
    <circle cx="404" cy="50" r="46" />
  </svg>
);

/** The logo, small, in a corner. */
export const Mark: React.FC<{ x: number; y: number; height: number }> = ({
  x,
  y,
  height,
}) => (
  <>
    <Lyre x={x} y={y} size={height} />
    <Wordmark
      x={x + height * 1.16}
      y={y - height * 0.09}
      width={height * 2.2}
    />
  </>
);

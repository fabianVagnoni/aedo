import { IVORY } from "./brand";

const SWING_HZ = 14;
const RING_MS = 1200;
const LINE = 4;

export type Pluck = { string: number; atMs: number };

/** How far a string still swings, from 1 down to 0, and where it is now. */
export function swing(sinceMs: number): { reach: number; now: number } {
  if (sinceMs < 0 || sinceMs >= RING_MS) return { reach: 0, now: 0 };
  const reach = (1 - sinceMs / RING_MS) ** 2;
  return {
    reach,
    now: reach * Math.cos((sinceMs / 1000) * SWING_HZ * 2 * Math.PI),
  };
}

/** The lyre's strings, from above the frame down to `toY`. A plucked one shows
 *  the space it sweeps, as a real string does to the eye. */
export const Strings: React.FC<{
  xs: number[];
  plucks: Pluck[];
  ms: number;
  width: number;
  height: number;
  toY?: number;
  /** How far a fresh pluck pulls a string, in px. */
  pull?: number;
  /** Held keys keep their strings humming. */
  hum?: number;
}> = ({ xs, plucks, ms, width, height, toY = height, pull = 40, hum = 0 }) => (
  <svg
    width={width}
    height={height}
    style={{ position: "absolute", left: 0, top: 0 }}
    fill="none"
  >
    {xs.map((x, i) => {
      const last = plucks.findLast((p) => p.string === i && p.atMs <= ms);
      const { reach, now } = swing(last ? ms - last.atMs : -1);
      const wide = pull * Math.max(reach, hum);
      const bow = (w: number) => `Q${x + w * 2} ${toY / 2}`;
      return (
        <g key={x}>
          {wide > 0.5 && (
            <path
              d={`M${x} -20${bow(-wide)} ${x} ${toY}${bow(wide)} ${x} -20`}
              fill={IVORY}
              fillOpacity={0.2}
            />
          )}
          <path
            d={`M${x} -20${bow(reach >= hum ? now * pull : wide)} ${x} ${toY}`}
            stroke={IVORY}
            strokeWidth={LINE}
          />
        </g>
      );
    })}
  </svg>
);

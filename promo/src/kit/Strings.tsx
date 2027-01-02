import { IVORY } from "./brand";

const SWING_HZ = 14;
const RING_MS = 1200;
const LINE = 4;

export type Pluck = { string: number; atMs: number };

/** How far a string swings to each side, 1 when just plucked and never under
 *  `hum`, and where it is now. */
export function swing(
  sinceMs: number,
  hum = 0,
): { reach: number; now: number } {
  const rung = sinceMs < 0 || sinceMs >= RING_MS;
  const reach = Math.max(hum, rung ? 0 : (1 - sinceMs / RING_MS) ** 2);
  if (reach === 0) return { reach: 0, now: 0 };
  return {
    reach,
    now: reach * Math.cos((sinceMs / 1000) * SWING_HZ * 2 * Math.PI),
  };
}

/** The lyre's strings, from above the frame, or `fromY`, down to `toY`. A plucked one shows
 *  the space it sweeps, as a real string does to the eye. */
export const Strings: React.FC<{
  xs: number[];
  plucks: Pluck[];
  ms: number;
  width: number;
  height: number;
  fromY?: number;
  toY?: number;
  /** How far a fresh pluck pulls a string, in px. */
  pull?: number;
  /** Held keys keep their strings humming. */
  hum?: number;
  opacity?: number;
}> = ({
  xs,
  plucks,
  ms,
  width,
  height,
  fromY = -20,
  toY = height,
  pull = 40,
  hum = 0,
  opacity = 1,
}) => (
  <svg
    width={width}
    height={height}
    style={{ position: "absolute", left: 0, top: 0, opacity }}
    fill="none"
  >
    {xs.map((x, i) => {
      const last = plucks.findLast((p) => p.string === i && p.atMs <= ms);
      const { reach, now } = swing(last ? ms - last.atMs : -1, hum);
      const wide = pull * reach;
      const bow = (w: number) =>
        `Q${x + w * 2} ${(Math.max(0, fromY) + toY) / 2}`;
      return (
        <g key={x}>
          {wide > 0.5 && (
            <path
              d={`M${x} ${fromY}${bow(-wide)} ${x} ${toY}${bow(wide)} ${x} ${fromY}`}
              fill={IVORY}
              fillOpacity={0.2}
            />
          )}
          <path
            d={`M${x} ${fromY}${bow(now * pull)} ${x} ${toY}`}
            stroke={IVORY}
            strokeWidth={LINE}
          />
        </g>
      );
    })}
  </svg>
);

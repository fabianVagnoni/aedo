import { IVORY, SANS } from "./brand";

const TRAVEL_MS = 60;
const GAP = 22;
const HEIGHT = 0.88;
const LIP = 14;

/** Where each key's string comes down. */
export const keyCentres = (x: number, count: number, size = 150) =>
  Array.from({ length: count }, (_, i) => x + size / 2 + i * (size + GAP));

/** The keys of a shortcut. Each goes down at its own time. */
export const Keycaps: React.FC<{
  names: string[];
  x: number;
  y: number;
  ms: number;
  downAt?: number[];
  upAt?: number;
  size?: number;
}> = ({ names, x, y, ms, downAt = [], upAt = Infinity, size = 150 }) => (
  <>
    {names.map((name, i) => {
      const pressed = clamp((ms - (downAt[i] ?? Infinity)) / TRAVEL_MS);
      const depth = pressed * (1 - clamp((ms - upAt) / TRAVEL_MS));
      const lip = LIP - depth * (LIP - 3);
      const height = size * HEIGHT;
      return (
        <div
          key={name}
          data-line
          style={{
            position: "absolute",
            left: x + i * (size + GAP),
            top: y + (LIP - lip),
            width: size,
            height: height - (LIP - lip),
            borderRadius: 22,
            background: IVORY,
            borderBottom: `${lip}px solid #d5cabd`,
            display: "grid",
            placeItems: "center",
            font: `600 ${Math.round(size * 0.293)}px ${SANS}`,
            color: "#1d1a1e",
          }}
        >
          {name}
        </div>
      );
    })}
  </>
);

const clamp = (v: number) => Math.min(1, Math.max(0, v));

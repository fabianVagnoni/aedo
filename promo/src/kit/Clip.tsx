import type { CSSProperties, ReactNode } from "react";
import { Freeze, OffthreadVideo, staticFile, useVideoConfig } from "remotion";
import { drawn, type Box } from "../app/marks";

/** The part of a recording that is seen: its upper left corner in the
 *  recording's px, and how many times larger they are drawn. */
export type View = { x: number; y: number; scale: number };

/** Part of the way from one view to another, as a zoom looks even to the eye:
 *  each moment as many times larger than the last, around a point that stays
 *  still. */
export function zoom(from: View, to: View, part: number): View {
  const scale = from.scale * (to.scale / from.scale) ** part;
  const still = (a: number, b: number) =>
    (b * to.scale - a * from.scale) / (to.scale - from.scale);
  const along = (a: number, b: number) => {
    const point = still(a, b);
    return point - ((point - a) * from.scale) / scale;
  };
  return { x: along(from.x, to.x), y: along(from.y, to.y), scale };
}

/** One frame of a real recording in a window, at its own speed: the film says
 *  which frame. `children` are in the recording's px. */
export const Clip: React.FC<{
  clip: {
    file: string;
    fps: number;
    frames: number;
    width: number;
    height: number;
  };
  /** Since the recording's first frame. */
  ms: number;
  view: View;
  style: CSSProperties;
  children?: ReactNode;
}> = ({ clip, ms, view, style, children }) => {
  const { fps } = useVideoConfig();
  // To the microsecond: thirds of a second don't come out whole.
  const since = Math.floor((ms * clip.fps) / 1000 + 1e-3);
  const shown = Math.min(clip.frames - 1, Math.max(0, since));
  return (
    <div style={{ position: "absolute", overflow: "hidden", ...style }}>
      <div
        style={{
          position: "absolute",
          left: -view.x * view.scale,
          top: -view.y * view.scale,
          width: clip.width,
          height: clip.height,
          transform: `scale(${view.scale})`,
          transformOrigin: "0 0",
        }}
      >
        {/* Half way through the frame, so rounding can't give its neighbour. */}
        <Freeze frame={((shown + 0.5) * fps) / clip.fps}>
          <OffthreadVideo
            muted
            src={staticFile(clip.file)}
            style={{ width: clip.width, height: clip.height, display: "block" }}
          />
        </Freeze>
        {children}
      </div>
    </div>
  );
};

/** As thick as the one on the drawn card, at the recordings' 150%. */
const UNDERLINE_PX = 2.4;

/** The film's own mark over a recording, in its px: words underlined, from 0 to
 *  1, and the rest of them as far back as `back`. */
export const Marks: React.FC<{
  clip: { width: number; height: number };
  strokes: { x: number; y: number; width: number }[];
  rest: Box[];
  part: number;
  back: number;
  /** What the words are on. */
  paper: string;
  color: string;
}> = ({ clip, strokes, rest, part, back, paper, color }) => (
  <svg
    width={clip.width}
    height={clip.height}
    style={{ position: "absolute", left: 0, top: 0 }}
  >
    {rest.map((box) => (
      <rect key={box.y} {...box} fill={paper} opacity={back} />
    ))}
    {part > 0 && (
      <path
        d={drawn(strokes, part)
          .map(({ x, y, width }) => `M${x} ${y}h${width}`)
          .join("")}
        stroke={color}
        strokeWidth={UNDERLINE_PX}
        strokeLinecap="round"
      />
    )}
  </svg>
);

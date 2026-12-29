import { Html5Audio, Sequence, staticFile, useVideoConfig } from "remotion";

export type Cue = {
  atMs: number;
  /** Held sounds only: when it stops. It repeats until then. */
  toMs?: number;
  /** In public/. */
  file: string;
  volume: number;
  /** A single hit, which check-audio.mjs looks for in the mix. */
  sharp: boolean;
  why: string;
};

const FADE_IN_MS = 180;
const FADE_OUT_MS = 90;
/** Whatever still rings at the end of the film goes out with it. */
const END_MS = 500;

/** Every sound of a film, each on its frame. */
export const Mix: React.FC<{ cues: Cue[] }> = ({ cues }) => {
  const { fps, durationInFrames } = useVideoConfig();
  const frames = (ms: number) => Math.round((ms / 1000) * fps);
  return (
    <>
      {cues.map((cue, i) => {
        const from = frames(cue.atMs);
        const src = staticFile(cue.file);
        if (cue.toMs === undefined) {
          return (
            <Sequence key={i} from={from} name={cue.why} layout="none">
              <Html5Audio
                src={src}
                volume={(frame) =>
                  cue.volume *
                  Math.min(
                    1,
                    (durationInFrames - from - frame) / frames(END_MS),
                  )
                }
              />
            </Sequence>
          );
        }
        const length = frames(cue.toMs) - from;
        return (
          <Sequence
            key={i}
            from={from}
            durationInFrames={length}
            name={cue.why}
            layout="none"
          >
            <Html5Audio
              loop
              loopVolumeCurveBehavior="extend"
              src={src}
              volume={(frame) =>
                cue.volume *
                Math.min(
                  1,
                  (frame + 1) / frames(FADE_IN_MS),
                  (length - frame) / frames(FADE_OUT_MS),
                )
              }
            />
          </Sequence>
        );
      })}
    </>
  );
};

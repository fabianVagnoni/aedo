import { useCurrentFrame, useVideoConfig } from "remotion";
import { Mix } from "../../kit/Mix";
import { frameMs, shotAt } from "../../kit/timing";
import type { TakeA } from "../../takes/types";
import { SceneA } from "./scenes";
import { cuesA } from "./sound";
import { timelineA, type ShotIdA } from "./timeline";

export const FilmA: React.FC<{ take: TakeA }> = ({ take }) => {
  const { fps, width, height } = useVideoConfig();
  const ms = frameMs(useCurrentFrame(), fps);
  const { id } = shotAt(timelineA(take), ms);
  return (
    <>
      <SceneA id={id as ShotIdA} {...{ ms, take, width, height }} />
      <Mix cues={cuesA(take)} />
    </>
  );
};

import { useCurrentFrame, useVideoConfig } from "remotion";
import { Mix } from "../../kit/Mix";
import { frameMs, shotAt } from "../../kit/timing";
import type { TakeB } from "../../takes/types";
import { SceneB } from "./scenes";
import { cuesB } from "./sound";
import { timelineB, type ShotIdB } from "./timeline";

export const FilmB: React.FC<{ take: TakeB }> = ({ take }) => {
  const { fps, width, height } = useVideoConfig();
  const ms = frameMs(useCurrentFrame(), fps);
  const { id } = shotAt(timelineB(take), ms);
  return (
    <>
      <SceneB id={id as ShotIdB} {...{ ms, take, width, height }} />
      <Mix cues={cuesB(take)} />
    </>
  );
};

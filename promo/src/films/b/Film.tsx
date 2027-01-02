import { useCurrentFrame, useVideoConfig } from "remotion";
import { Mix } from "../../kit/Mix";
import { frameMs, shotAt, type Cut } from "../../kit/timing";
import type { TakeB } from "../../takes/types";
import { SceneB } from "./scenes";
import { cuesB } from "./sound";
import { timelineB, type ShotIdB } from "./timeline";

export const FilmB: React.FC<{ take: TakeB; cut: Cut }> = ({ take, cut }) => {
  const { fps, width, height } = useVideoConfig();
  const ms = frameMs(useCurrentFrame(), fps);
  const { id } = shotAt(timelineB(take, cut), ms);
  return (
    <>
      <SceneB id={id as ShotIdB} {...{ ms, take, cut, width, height }} />
      {cut !== "loop" && <Mix cues={cuesB(take, cut)} />}
    </>
  );
};

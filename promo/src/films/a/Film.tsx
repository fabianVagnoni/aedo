import { useCurrentFrame, useVideoConfig } from "remotion";
import { Mix } from "../../kit/Mix";
import { frameMs, shotAt, type Cut } from "../../kit/timing";
import type { TakeA } from "../../takes/types";
import { SceneA } from "./scenes";
import { cuesA } from "./sound";
import { timelineA, type ShotIdA } from "./timeline";

export const FilmA: React.FC<{ take: TakeA; cut: Cut }> = ({ take, cut }) => {
  const { fps, width, height } = useVideoConfig();
  const ms = frameMs(useCurrentFrame(), fps);
  const { id } = shotAt(timelineA(take, cut), ms);
  return (
    <>
      <SceneA id={id as ShotIdA} {...{ ms, take, cut, width, height }} />
      {cut !== "loop" && <Mix cues={cuesA(take, cut)} />}
    </>
  );
};

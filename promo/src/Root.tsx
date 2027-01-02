import { Composition, useCurrentFrame } from "remotion";
import type { VoiceNote } from "@/bindings";
import { AppCard } from "./app/AppCard";
import { AppPill } from "./app/AppPill";
import { FilmA } from "./films/a/Film";
import { cuesA } from "./films/a/sound";
import { timelineA } from "./films/a/timeline";
import { FilmB } from "./films/b/Film";
import { cuesB } from "./films/b/sound";
import { timelineB } from "./films/b/timeline";
import { Still, type StillProps } from "./films/Still";
import { Mix } from "./kit/Mix";
import { A } from "./takes/a";
import { B } from "./takes/b";

const FPS = 60;
const WIDE = { width: 1920, height: 1080 };
const TALL = { width: 1080, height: 1920 };
/** Only the first is ever drawn, but a recording in it can show no frame past
 *  the last: the longest has 428 of these. */
const STILL_FRAMES = 600;

/** FilmA, FilmB, VerticalA, VerticalB, LoopA and LoopB. */
const CUTS = [
  { name: "Film", cut: "film", size: WIDE },
  { name: "Vertical", cut: "tall", size: TALL },
  { name: "Loop", cut: "loop", size: WIDE },
] as const;

const TRANSCRIBING: VoiceNote = {
  id: 1,
  app: "whatsapp",
  kind: "voice_note",
  length_secs: 124,
  state: { state: "transcribing", percent: 0 },
  text: null,
  description: null,
  describe: "none",
  tip: false,
};

/** For compare-app.mjs --order: every frame is different. */
const AppCardOrder = () => {
  const percent = Math.round((useCurrentFrame() / 59) * 100);
  return (
    <AppCard
      note={{ ...TRANSCRIBING, state: { state: "transcribing", percent } }}
      lang="es"
      scale={2}
      scroll={0}
    />
  );
};

/** For compare-app.mjs pill --order: clock, bars, words and animations all move. */
const AppPillOrder = () => {
  const frame = useCurrentFrame();
  return (
    <AppPill
      state={{
        mode: "live",
        committed: "Hi Sam, the train gets in".slice(0, 6 + (frame % 20)),
        tentative: "at six",
        bars: Array.from(
          { length: 9 },
          (_, i) => ((frame * 7 + i * 3) % 10) / 10,
        ),
        elapsedS: Math.floor(frame / 10),
        openness: Math.min(1, frame / 20),
        sinceMs: (frame / FPS) * 1000,
      }}
      lang="en"
      scale={2}
    />
  );
};

const frames = (ms: number) => Math.round((ms / 1000) * FPS);

const WideStill = (props: StillProps) => <Still {...props} {...WIDE} />;
const TallStill = (props: StillProps) => <Still {...props} {...TALL} />;

export const Root = () => (
  <>
    <Composition
      id="AppCard"
      component={AppCard}
      width={1440}
      height={1440}
      fps={FPS}
      durationInFrames={1}
      defaultProps={{
        note: TRANSCRIBING,
        lang: "es" as const,
        scale: 4,
        scroll: 0,
      }}
    />
    <Composition
      id="AppCardOrder"
      component={AppCardOrder}
      width={720}
      height={720}
      fps={FPS}
      durationInFrames={60}
    />
    <Composition
      id="AppPill"
      component={AppPill}
      width={1600}
      height={480}
      fps={FPS}
      durationInFrames={1}
      defaultProps={{
        state: { mode: "reading" as const, sinceMs: 1000 },
        lang: "en" as const,
        scale: 4,
      }}
    />
    <Composition
      id="AppPillOrder"
      component={AppPillOrder}
      width={800}
      height={240}
      fps={FPS}
      durationInFrames={60}
    />
    <Composition
      id="Still"
      component={WideStill}
      {...WIDE}
      fps={FPS}
      durationInFrames={STILL_FRAMES}
      defaultProps={{
        film: "a" as const,
        cut: "film" as const,
        id: "arrive",
        words: null,
        probe: false,
      }}
    />
    <Composition
      id="StillTall"
      component={TallStill}
      {...TALL}
      fps={FPS}
      durationInFrames={STILL_FRAMES}
      defaultProps={{
        film: "a" as const,
        cut: "tall" as const,
        id: "arrive",
        words: null,
        probe: false,
      }}
    />
    {CUTS.map(({ name, cut, size }) => [
      <Composition
        key={`${name}A`}
        id={`${name}A`}
        component={FilmA}
        {...size}
        fps={FPS}
        durationInFrames={frames(timelineA(A, cut).totalMs)}
        defaultProps={{ take: A, cut }}
      />,
      <Composition
        key={`${name}B`}
        id={`${name}B`}
        component={FilmB}
        {...size}
        fps={FPS}
        durationInFrames={frames(timelineB(B, cut).totalMs)}
        defaultProps={{ take: B, cut }}
      />,
    ])}
    {/* The sound alone, for check-audio.mjs. */}
    {CUTS.filter(({ cut }) => cut !== "loop").map(({ name, cut }) => [
      <Composition
        key={`Sound${name}A`}
        id={`Sound${name}A`}
        component={Mix}
        {...WIDE}
        fps={FPS}
        durationInFrames={frames(timelineA(A, cut).totalMs)}
        defaultProps={{ cues: cuesA(A, cut) }}
      />,
      <Composition
        key={`Sound${name}B`}
        id={`Sound${name}B`}
        component={Mix}
        {...WIDE}
        fps={FPS}
        durationInFrames={frames(timelineB(B, cut).totalMs)}
        defaultProps={{ cues: cuesB(B, cut) }}
      />,
    ])}
  </>
);

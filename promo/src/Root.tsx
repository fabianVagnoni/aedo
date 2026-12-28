import { Composition, useCurrentFrame } from "remotion";
import type { VoiceNote } from "@/bindings";
import { AppCard } from "./app/AppCard";
import { AppPill } from "./app/AppPill";

const FPS = 60;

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
      scrollPx={0}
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
        scrollPx: 0,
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
  </>
);

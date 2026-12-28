import { Composition, useCurrentFrame } from "remotion";
import type { VoiceNote } from "@/bindings";
import { AppCard } from "./app/AppCard";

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
  </>
);

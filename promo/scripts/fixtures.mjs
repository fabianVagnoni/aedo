// The states compare-app.mjs checks, in the app's own data shapes.
const START =
  "Hola, perdona que te mande un audio, es que voy andando y se me congelan los dedos. A ver, por dónde empiezo. ¿Te acuerdas de que Luis iba a mirar lo del restaurante? Pues no. Bueno, sí, pero no el que dijimos, el otro, el de la esquina, el que antes era una ferretería. Que yo ni sabía que habían abierto.";
const END = "Total, que la cena es a las nueve.";

const words = (n) => {
  const pool = START.split(" ");
  const tail = END.split(" ");
  const body = Array.from(
    { length: n - tail.length },
    (_, i) => pool[i % pool.length],
  );
  return [...body, ...tail].join(" ");
};

const note = (state, text = null) => ({
  id: 1,
  app: "whatsapp",
  kind: "voice_note",
  length_secs: 124,
  state,
  text,
  description: null,
  describe: "none",
  tip: false,
});

export const CARDS = {
  saving: { note: note({ state: "saving" }), scroll: 0 },
  transcribing: {
    note: note({ state: "transcribing", percent: 62 }),
    scroll: 0,
  },
  "done-60": { note: note({ state: "done" }, words(60)), scroll: 0 },
  "done-300-top": { note: note({ state: "done" }, words(300)), scroll: 0 },
  "done-300-end": { note: note({ state: "done" }, words(300)), scroll: 1 },
};

const BARS = [0.15, 0.4, 0.8, 0.65, 0.35, 0.75, 1, 0.55, 0.3];

export const PILLS = {
  // Listening, before the first word: small, and with no text at all.
  "live-silent": {
    mode: "live",
    committed: "",
    tentative: "",
    bars: BARS,
    elapsedS: 0,
    openness: 0,
    sinceMs: 600,
  },
  live: {
    mode: "live",
    committed: "Pick up milk and eggs",
    tentative: "on the way home",
    bars: BARS,
    elapsedS: 1,
    openness: 1,
    sinceMs: 1000,
  },
  // Longer than the pill shows: it keeps the newest lines and fades the oldest.
  "live-long": {
    mode: "live",
    committed:
      "Hi Sam, um, the the train gets in at six. Could you make it a window seat? I would like to look at the sea for a while",
    tentative: "before we get there",
    bars: BARS,
    elapsedS: 72,
    openness: 1,
    sinceMs: 1000,
  },
  working: {
    mode: "working",
    kind: "transcribing",
    committed: "Pick up milk and eggs on the way home",
    tentative: "",
    sinceMs: 1000,
  },
  reading: { mode: "reading", sinceMs: 1000 },
};

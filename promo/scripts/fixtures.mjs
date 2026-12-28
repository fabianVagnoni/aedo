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
  saving: { note: note({ state: "saving" }), scrollPx: 0 },
  transcribing: {
    note: note({ state: "transcribing", percent: 62 }),
    scrollPx: 0,
  },
  "done-60": { note: note({ state: "done" }, words(60)), scrollPx: 0 },
  "done-300-top": { note: note({ state: "done" }, words(300)), scrollPx: 0 },
  // JSON has no Infinity, so the end is a number no card reaches.
  "done-300-end": { note: note({ state: "done" }, words(300)), scrollPx: 1e6 },
};

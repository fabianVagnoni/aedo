import type { TakeA } from "./types";

/** A draft: written, not transcribed, and with made-up waits. */
export const A: TakeA = {
  final: false,
  source: null,
  text: [
    "Hola, perdona que te mande un audio, es que voy andando y se me congelan los dedos.",
    "A ver, por dónde empiezo. ¿Te acuerdas de que Luis iba a mirar lo del restaurante? Pues no.",
    "Bueno, sí, pero no el que dijimos, el otro, el de la esquina, el que antes era una ferretería.",
    "Que yo ni sabía que habían abierto. Que por cierto, muy majos.",
    "Total, que llamo yo, porque si no llamo yo aquí no llama nadie.",
    "Y me coge un chico, que no sé si era el dueño, y le digo que somos seis.",
    "Y me dice que a las ocho no puede ser, que a las ocho están completos.",
    "Y yo, pues a las ocho y media. Y tampoco.",
    "Y se pone a mirar la agenda, y yo ahí esperando, con un frío.",
    "Total, que la cena es a las nueve.",
  ].join(" "),
  answer: "Total, que la cena es a las nueve.",
  lengthSecs: 124,
  cardMs: 120,
  waitMs: 5000,
  progress: [
    { atMs: 900, percent: 0 },
    { atMs: 1500, percent: 14 },
    { atMs: 2100, percent: 29 },
    { atMs: 2700, percent: 45 },
    { atMs: 3300, percent: 62 },
    { atMs: 3900, percent: 78 },
    { atMs: 4500, percent: 93 },
  ],
};

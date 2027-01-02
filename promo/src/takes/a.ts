import type { TakeA } from "./types";

/** Written for the film. Its waits are what Aedo takes with a message this long:
 *  33 seconds of audio took it 0.7 on an RTX 5070, and 1.3 to get there. */
export const A: TakeA = {
  staged: true,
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
  waitMs: 4000,
  progress: [
    { atMs: 900, percent: 0 },
    { atMs: 1400, percent: 17 },
    { atMs: 1900, percent: 35 },
    { atMs: 2400, percent: 52 },
    { atMs: 2900, percent: 70 },
    { atMs: 3400, percent: 87 },
  ],
};

import { BLACK, CLAY, IVORY, SERIF } from "./brand";

// An aedo, the singer who recited poems aloud in ancient Greece, drawn the way
// black-figure vases were: a black shape with its lines scratched through to the
// clay, the eye seen from the front, and his words leaving his mouth. Drawn for
// this film, not traced from any vase.

const steps = (count: number) =>
  Array.from({ length: count }, (_, i) => (i + 0.5) / count);

const BODY =
  "M60 1080C58 900 88 812 158 768C200 742 226 728 232 690L236 560L408 560C398 640 400 676 416 704C480 742 548 772 598 828C634 876 654 950 660 1080Z";
const HEAD =
  "M304 104C372 102 424 134 444 188C454 214 460 238 466 262L528 360C535 373 529 384 514 386L492 389C487 394 489 399 495 404C504 413 502 422 493 426L432 440L478 482C489 489 488 500 478 504C474 509 477 514 484 520C526 570 552 632 562 700C502 694 448 670 404 626L300 640L146 560C140 440 144 330 158 268C176 172 226 106 304 104Z";
const HAIRBAND =
  "M159 262C236 262 352 226 441 178L450 204C360 254 240 292 153 294Z";

/** The locks down his back: where each one is, and how far it falls. */
const LOCKS = [
  { x: 162, end: 676 },
  { x: 190, end: 700 },
  { x: 218, end: 716 },
  { x: 246, end: 712 },
  { x: 274, end: 694 },
];
const LOCK_TOP = 452;

const CUTS = [
  // Ear.
  "M262 352C238 340 226 362 232 386C238 410 254 420 266 410C276 402 272 392 262 390C252 388 252 374 262 370",
  // Brow, and the eye seen from the front.
  "M366 290C394 268 428 262 458 270",
  "M326 330L346 324C372 298 420 296 452 322C420 344 374 346 346 324",
  // Nostril.
  "M494 372C484 362 472 368 474 380",
  // Moustache and the edge of the beard.
  "M482 404C452 404 420 414 398 438",
  "M268 424C292 462 340 474 374 456C388 448 396 440 398 438C400 470 420 498 450 508",
  // Collar and the two edges of the cloak's border.
  "M236 716C280 762 366 766 420 714",
  "M420 714C430 800 380 900 260 1080",
  "M452 730C464 820 418 930 306 1080",
  // Folds.
  "M150 790C118 850 104 940 100 1080",
  "M190 760C158 820 146 930 144 1080",
  "M226 736C204 800 192 920 194 1080",
  "M262 754C256 830 244 940 240 1080",
  "M508 768C524 850 500 960 420 1080",
  "M556 802C578 880 566 970 512 1080",
  "M596 842C620 910 618 990 594 1080",
];

const WORD = "ΑΟΙΔΟΣ";
export const WORD_LETTERS = WORD.length;

/** Fills a box 660 wide and 1080 tall, at real size, from the frame's foot. */
export const Reciter: React.FC<{
  x: number;
  height: number;
  /** How many letters have left his mouth. */
  letters: number;
}> = ({ x, height, letters }) => (
  <svg
    width={1080}
    height={1080}
    viewBox="0 0 1080 1080"
    style={{ position: "absolute", left: x, top: height - 1080 }}
    fill="none"
    stroke={CLAY}
    strokeWidth={4}
    strokeLinecap="round"
    strokeLinejoin="round"
  >
    <g fill={BLACK} stroke="none">
      <path d={BODY} />
      <path d={HEAD} />
      {LOCKS.map(({ x: at, end }) => (
        <path
          key={at}
          d={`M${at - 16} ${LOCK_TOP}C${at - 22} ${LOCK_TOP + 90} ${at - 20} ${end - 60} ${at - 10} ${end}C${at - 4} ${end + 16} ${at + 10} ${end + 16} ${at + 14} ${end}C${at + 22} ${end - 70} ${at + 20} ${LOCK_TOP + 90} ${at + 18} ${LOCK_TOP}Z`}
        />
      ))}
    </g>

    {CUTS.map((d) => (
      <path key={d} d={d} />
    ))}
    <circle cx={402} cy={321} r={16} />
    <circle cx={402} cy={321} r={6} fill={CLAY} stroke="none" />

    <g strokeWidth={3}>
      {LOCKS.slice(1).map(({ x: at, end }, i) => (
        <path
          key={at}
          d={`M${at - 13} ${LOCK_TOP + 6}C${at - 22} ${LOCK_TOP + 90} ${at - 17} ${end - 80} ${at - 9} ${Math.min(end, LOCKS[i].end) - 4}`}
        />
      ))}
      {LOCKS.flatMap(({ x: at, end }, i) =>
        steps(7).map((t, k) => {
          const y = LOCK_TOP + 18 + k * 34 + (i % 2) * 16;
          return (
            y < end - 24 && (
              <path key={`${at} ${t}`} d={`M${at - 9} ${y}q9 9 18 0`} />
            )
          );
        }),
      )}
      {/* Hair, combed from the crown to the band. */}
      {steps(8).map((t) => (
        <path
          key={t}
          d={`M${178 + t * 244} ${252 - 6 * t - 66 * t * t}C${176 + t * 250} ${206 - t * 20} ${258 + t * 78} ${168 - t * 6} ${272 + t * 48} 129`}
        />
      ))}
      {/* Curls under the band, from the ear to the forehead. */}
      {steps(9).map((t) => {
        const cx = 188 + t * 262;
        const cy = 310 - 10 * t - 78 * t * t;
        return (
          <path
            key={t}
            d={`M${cx - 12} ${cy}a12 12 0 1 0 24 -5a6.5 6.5 0 1 0 -12 5`}
          />
        );
      })}
      {/* Beard, combed to its point. */}
      {steps(9).map((t) => (
        <path
          key={t}
          d={`M${304 + t * 146} ${482 - 14 * Math.sin(t * Math.PI) + t * 40}C${322 + t * 150} ${530 + t * 30} ${362 + t * 154} ${566 + t * 56} ${408 + t * 138} ${612 + t * 70}`}
        />
      ))}
    </g>

    <path d={HAIRBAND} fill={IVORY} stroke="none" />
    <g fill={CLAY} stroke="none">
      {steps(9).map((t) => (
        <circle
          key={t}
          cx={172 + t * 262}
          cy={275 - 6 * t - 76 * t * t}
          r={5.5}
        />
      ))}
      {/* The cloak's border. */}
      {steps(9).map((t) => {
        const cx = 438 + 6 * t - 156 * t * t;
        const cy = 734 + t * 330;
        return <path key={t} d={`M${cx - 11} ${cy}l11 -11l11 11l-11 11z`} />;
      })}
    </g>

    {/* ΑΟΙΔΟΣ, singer: the Greek word that aedo comes from. */}
    <path
      id="reciter-breath"
      d="M528 440C620 424 720 372 800 262"
      stroke="none"
    />
    <text
      data-small
      fill={IVORY}
      stroke="none"
      fontFamily={SERIF}
      fontSize={46}
      letterSpacing={14}
    >
      <textPath href="#reciter-breath">{WORD.slice(0, letters)}</textPath>
    </text>
  </svg>
);

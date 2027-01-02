// Stands in for Aedo's Rust side, so the app's own React components run with no
// app behind them. Used by the films and, injected into the app's real pages,
// by scripts/compare-app.mjs.
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import type { VoiceNote } from "@/bindings";

// The card window's limits, from src-tauri/src/voice_notes/card.rs.
const CARD_MIN_HEIGHT = 72;
const CARD_MAX_HEIGHT = 360;
/** The card's 1px borders, which it adds unscaled (VoiceNoteCard.tsx). */
const CARD_BORDERS = 2;

let language = "en";
let notes: VoiceNote[] = [];
let reportedHeight = 0;
let onHeight: (() => void) | null = null;
/** The note the mounted card read last, null while it has read none. */
let drawnNote: string | null = null;
/** The events the mounted component listens to. */
let listening = new Set<string>();

type Internals = {
  invoke: (cmd: string, args?: unknown, options?: unknown) => Promise<unknown>;
};

export function installBackend(): void {
  mockIPC(
    (cmd, args) => {
      switch (cmd) {
        case "voice_notes_list":
          return notes;
        case "voice_notes_card_height":
          reportedHeight = (args as { height: number }).height;
          onHeight?.();
          return null;
        case "get_app_settings":
          return {
            app_language: language,
            theme: "light",
            overlay_position: "bottom",
          };
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  listening = new Set();
  drawnNote = null;
  const internals = (window as unknown as { __TAURI_INTERNALS__: Internals })
    .__TAURI_INTERNALS__;
  const invoke = internals.invoke;
  internals.invoke = (cmd, args, options) => {
    if (cmd === "plugin:event|listen") {
      listening.add((args as { event: string }).event);
    }
    return invoke(cmd, args, options);
  };
}

export function setLanguage(lang: string): void {
  language = lang;
}

/** True once a page's component has mounted and can be driven. */
export function ready(kind: "card" | "pill"): boolean {
  // The pill listens to this one last (RecordingOverlay.tsx).
  return kind === "card"
    ? reportedHeight > 0
    : listening.has("model-state-changed");
}

/** The note, telling when the card reads it to draw it. */
function watched(note: VoiceNote): VoiceNote {
  return {
    ...note,
    get state() {
      drawnNote = JSON.stringify(note);
      return note.state;
    },
  };
}

/** What the card shows if it asks before the first event. */
export function primeCard(note: VoiceNote): void {
  notes = [watched(note)];
}

/** Shows `note` on the mounted card. Resolves when the card has drawn it: it
 *  reports its height from a layout effect on every new list. It also reports
 *  at other times, sometimes with the old list still on it or none at all, so
 *  only a height that comes after it has read this note counts. */
export async function driveCard(note: VoiceNote): Promise<void> {
  // A new array each time, or React would skip an unchanged state.
  notes = [watched(note)];
  const drawn = new Promise<void>((resolve) => {
    onHeight = () => {
      if (drawnNote === JSON.stringify(note)) resolve();
    };
  });
  await emit("voice-notes-changed", { notes });
  await drawn;
  onHeight = null;
}

/** The card's height in its own px, as Rust would size the window. `drawnScale`
 *  is how much larger than real size the card is drawn: it measures itself on
 *  screen, so its report is that much too tall. */
export function cardHeight(drawnScale = 1): number {
  const content = (reportedHeight - CARD_BORDERS) / drawnScale;
  // The app rounds up; the small slack undoes rounding already done larger.
  const height = Math.ceil(content - 0.01) + CARD_BORDERS;
  return Math.min(CARD_MAX_HEIGHT, Math.max(CARD_MIN_HEIGHT, height));
}

export type PillState =
  | {
      mode: "live";
      /** Words that won't change any more, and words that still can. */
      committed: string;
      tentative: string;
      /** Nine levels from 0 to 1. */
      bars: number[];
      elapsedS: number;
      /** 0 is the small pill, 1 the open panel. */
      openness: number;
      /** Since the pill appeared. */
      sinceMs: number;
    }
  | {
      mode: "working";
      kind: "transcribing" | "polishing";
      committed: string;
      tentative: string;
      sinceMs: number;
    }
  | { mode: "reading"; sinceMs: number };

/** Each level event moves the bars 30% of the way (RecordingOverlay.tsx), so
 *  this many leave them where the levels are. */
const SETTLE_EVENTS = 40;
const SECOND = 1000;

/** Shows `state` on the mounted pill. Resolves when the pill has drawn it. */
export async function drivePill(state: PillState): Promise<void> {
  await until("the pill to listen", () => ready("pill"));
  if (state.mode === "reading") {
    await emit("show-overlay", "reading");
    await until("the reading pill", () => find(".sread"));
    return;
  }

  const before = find(".scard");
  const tick = catchSecondTimer();
  try {
    await emit("show-overlay", "streaming");
    // Every session gets a new element.
    await until("a new session", () => {
      const now = find(".scard");
      return now && now !== before;
    });
    await emit("recording-ready");
    await until("the pill's clock", () => tick.caught());
  } finally {
    tick.release();
  }
  const seconds = state.mode === "live" ? state.elapsedS : 0;
  for (let i = 0; i < seconds; i++) tick.run();
  if (state.mode === "live") {
    const levels = [...state.bars, ...Array(16 - state.bars.length).fill(0)];
    for (let i = 0; i < SETTLE_EVENTS; i++) await emit("mic-level", levels);
  }
  const { committed, tentative } = state;
  if (!committed && !tentative) {
    // The words are how we know the levels above are drawn. Silence has none,
    // so say something and take it back.
    await emit("stream-text-event", { committed, tentative: "…" });
    await until("a word", () => find(".tentative")?.textContent === "…");
  }
  await emit("stream-text-event", { committed, tentative });
  if (state.mode === "working") {
    await emit("stream-phase-event", { phase: "working", kind: state.kind });
  }

  // The pill shows its clock once it has opened for the first words.
  const clock = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  await until("the pill's words", () => {
    const shown =
      find(".committed")?.textContent === (committed ? `${committed} ` : "") &&
      find(".tentative")?.textContent === tentative;
    return state.mode === "live"
      ? shown &&
          find(".stimer")?.textContent ===
            (committed || tentative ? clock : undefined)
      : shown && find(".sspinner");
  });
}

/** Puts every CSS animation under `root` at `ms` and stops it there. */
export function seekAnimations(root: Element, ms: number): void {
  for (const animation of root.getAnimations({ subtree: true })) {
    if (animation instanceof CSSTransition) {
      animation.finish();
    } else {
      animation.pause();
      animation.currentTime = ms;
    }
  }
}

const find = (selector: string) => document.querySelector(selector);

/** Waits for React to draw: it commits a little after each event. */
async function until(what: string, done: () => unknown): Promise<void> {
  for (let tries = 0; tries < 500; tries++) {
    if (done()) return;
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  throw new Error(`Gave up waiting for ${what}`);
}

/** The pill counts its seconds with a one-second interval. Takes that interval's
 *  place until `release`, so the film can count them instead. */
function catchSecondTimer() {
  const real = window.setInterval;
  let callback: (() => void) | null = null;
  window.setInterval = ((handler: () => void, ms?: number, ...rest: []) => {
    if (ms !== SECOND) return real(handler, ms, ...rest);
    callback = handler;
    return 0;
  }) as typeof window.setInterval;
  return {
    caught: () => callback !== null,
    release: () => {
      window.setInterval = real;
    },
    run: () => callback?.(),
  };
}

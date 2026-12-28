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
}

export function setLanguage(lang: string): void {
  language = lang;
}

/** True once a page's component has mounted and reported to the backend. */
export function ready(): boolean {
  return reportedHeight > 0;
}

/** What the card shows if it asks before the first event. */
export function primeCard(note: VoiceNote): void {
  notes = [note];
}

/** Shows `note` on the mounted card. Resolves when the card has drawn it: it
 *  reports its height from a layout effect on every new list. */
export async function driveCard(note: VoiceNote): Promise<void> {
  // A new array each time, or React would skip an unchanged state.
  notes = [note];
  const drawn = new Promise<void>((resolve) => {
    onHeight = resolve;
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

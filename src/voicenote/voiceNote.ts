/**
 * The card's small rules, kept out of the component so they can be tested with plain bun.
 */
import type { NoteState, VoiceNote } from "@/bindings";

const twoDigits = (n: number) => String(n).padStart(2, "0");

/** A note's length as WhatsApp shows it: `m:ss`, or `h:mm:ss` from an hour on. */
export function formatLength(secs: number): string {
  const total = Math.max(0, Math.floor(secs));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  return hours > 0
    ? `${hours}:${twoDigits(minutes)}:${twoDigits(seconds)}`
    : `${minutes}:${twoDigits(seconds)}`;
}

const STATE_KEYS: Record<NoteState["state"], string> = {
  saving: "voiceNote.state.saving",
  not_saved: "voiceNote.state.notSaved",
  waiting: "voiceNote.state.waiting",
  transcribing: "voiceNote.state.transcribing",
  done: "voiceNote.state.done",
  failed: "voiceNote.state.failed",
  model_not_ready: "voiceNote.state.modelNotReady",
  too_long: "voiceNote.state.tooLong",
};

/** The translation key that names a note's state. */
export function stateKey(state: NoteState["state"]): string {
  return STATE_KEYS[state];
}

/** Whether the download popup tip shows under the note: it sits under its text. */
export function showsTip(note: Pick<VoiceNote, "tip" | "state">): boolean {
  return note.tip && note.state.state === "done";
}

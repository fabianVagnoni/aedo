/**
 * The card's small rules, kept out of the component so they can be tested with plain bun.
 */
import type { DescribeState, Kind, NoteState, VoiceNote } from "@/bindings";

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

/**
 * How long an item has been listened to, from `sinceMs` (Unix ms at the press)
 * to `nowMs`, as `m:ss`. A clock that went back shows 0:00.
 */
export function formatElapsed(sinceMs: number, nowMs: number): string {
  return formatLength((nowMs - sinceMs) / 1000);
}

const STATE_KEYS: Record<NoteState["state"], string> = {
  listening: "voiceNote.state.listening",
  saving: "voiceNote.state.saving",
  not_saved: "voiceNote.state.notSaved",
  waiting: "voiceNote.state.waiting",
  transcribing: "voiceNote.state.transcribing",
  done: "voiceNote.state.done",
  failed: "voiceNote.state.failed",
  model_not_ready: "voiceNote.state.modelNotReady",
  too_long: "voiceNote.state.tooLong",
  too_big: "voiceNote.state.tooBig",
  no_sound: "voiceNote.state.noSound",
  could_not_play: "voiceNote.state.couldNotPlay",
};

/** The translation key that names a note's state. */
export function stateKey(state: NoteState["state"]): string {
  return STATE_KEYS[state];
}

const KIND_KEYS: Record<Kind, string> = {
  voice_note: "voiceNote.kind.voiceNote",
  video: "voiceNote.kind.video",
  sticker: "voiceNote.kind.sticker",
  voice_message: "voiceNote.kind.voiceMessage",
};

/**
 * The translation key of an item's header, "Video from {{app}}". For a file
 * whose messenger isn't known, i18next's context `unknown` picks the same key
 * with `_unknown`, which has no app in it.
 */
export function kindKey(kind: Kind): string {
  return KIND_KEYS[kind];
}

/**
 * The line under an item's words about its description: "Describing…" while
 * it is being written, "Couldn't describe it" when it failed, else none.
 */
export function describeKey(describe: DescribeState): string | null {
  switch (describe) {
    case "describing":
      return "voiceNote.describing";
    case "failed":
      return "voiceNote.couldNotDescribe";
    default:
      return null;
  }
}

const hasWords = (text: string | null) => Boolean(text?.trim());

/** Whether an item has something to copy: its words or its description. */
export function hasCopy(
  note: Pick<VoiceNote, "text" | "description">,
): boolean {
  return hasWords(note.text) || hasWords(note.description);
}

/**
 * Whether a done item says it has no words: only when it has none and no
 * description, shown or on its way (a description stands alone).
 */
export function showsNoWords(
  note: Pick<VoiceNote, "text" | "description" | "describe">,
): boolean {
  return (
    !hasWords(note.text) &&
    !hasWords(note.description) &&
    note.describe !== "describing"
  );
}

/** What a done item with no words says: only a sticker is "no words". */
export function noWordsKey(kind: Kind): string {
  return kind === "sticker"
    ? "voiceNote.state.noWords"
    : "voiceNote.state.noSpeech";
}

/** Whether the download popup tip shows under the note: it sits under its text. */
export function showsTip(note: Pick<VoiceNote, "tip" | "state">): boolean {
  return note.tip && note.state.state === "done";
}

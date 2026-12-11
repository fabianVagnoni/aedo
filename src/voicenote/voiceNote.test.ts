import assert from "node:assert/strict";
import type { Kind, NoteState } from "@/bindings";
import en from "../i18n/locales/en/translation.json";
import {
  describeKey,
  formatElapsed,
  formatLength,
  hasCopy,
  kindKey,
  noWordsKey,
  showsNoWords,
  showsTip,
  stateKey,
} from "./voiceNote";

// Lengths read like WhatsApp's own: m:ss, then h:mm:ss past an hour.
assert.equal(formatLength(7), "0:07");
assert.equal(formatLength(94), "1:34");
assert.equal(formatLength(3723), "1:02:03");
assert.equal(formatLength(0), "0:00");
assert.equal(formatLength(600), "10:00");
assert.equal(formatLength(3600), "1:00:00");

// A listen's elapsed time, from the press: whole seconds as m:ss, never
// negative when the clock went back.
const pressed = 1_765_000_000_000;
assert.equal(formatElapsed(pressed, pressed), "0:00");
assert.equal(formatElapsed(pressed, pressed + 999), "0:00");
assert.equal(formatElapsed(pressed, pressed + 4_000), "0:04");
assert.equal(formatElapsed(pressed, pressed + 65_400), "1:05");
assert.equal(formatElapsed(pressed, pressed + 600_000), "10:00");
assert.equal(formatElapsed(pressed, pressed - 3_000), "0:00");

// Every state has its own key, and each one is in the English locale.
const states: Record<NoteState["state"], string> = {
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
const inEnglish = (key: string) =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) => (node as Record<string, unknown>)?.[part],
      en,
    );
for (const [state, key] of Object.entries(states)) {
  assert.equal(stateKey(state as NoteState["state"]), key);
  assert.equal(typeof inEnglish(key), "string", `${key} is missing in English`);
}

// Every kind names its header, with the app in it, and each key is in English.
const kinds: Record<Kind, string> = {
  voice_note: "voiceNote.kind.voiceNote",
  video: "voiceNote.kind.video",
  sticker: "voiceNote.kind.sticker",
  voice_message: "voiceNote.kind.voiceMessage",
};
for (const [kind, key] of Object.entries(kinds)) {
  assert.equal(kindKey(kind as Kind), key);
  const text = inEnglish(key);
  assert.equal(typeof text, "string", `${key} is missing in English`);
  assert.ok((text as string).includes("{{app}}"), `${key} names the app`);
  // The same header without an app, for a file whose messenger isn't known.
  assert.equal(typeof inEnglish(`${key}_unknown`), "string");
}
assert.equal(typeof en.voiceNote.app.instagram, "string");

// A done item with no words says why, by kind: only a sticker has "no words";
// a video or a voice message that nobody speaks in has "no speech".
assert.equal(noWordsKey("sticker"), "voiceNote.state.noWords");
for (const kind of ["video", "voice_message", "voice_note"] as const) {
  assert.equal(noWordsKey(kind), "voiceNote.state.noSpeech");
}
for (const key of ["voiceNote.state.noWords", "voiceNote.state.noSpeech"]) {
  assert.equal(typeof inEnglish(key), "string", `${key} is missing in English`);
}

// The download popup tip shows under a note's text: only on a done note that
// carries it (a retry from History makes it wait again for a while).
const done: NoteState = { state: "done" };
assert.equal(showsTip({ tip: true, state: done }), true);
assert.equal(showsTip({ tip: false, state: done }), false);
assert.equal(showsTip({ tip: true, state: { state: "waiting" } }), false);
assert.equal(typeof en.voiceNote.downloadTip, "string");
// A listening item's Stop and its line about the browser.
assert.equal(typeof en.voiceNote.stop, "string");
assert.equal(typeof en.voiceNote.stopAria, "string");
assert.equal(typeof en.voiceNote.quietBrowser, "string");
assert.equal(typeof en.voiceNote.gotIt, "string");

// A description's line under the words: while it is written, or when it
// failed; nothing once it is there (or never asked for).
assert.equal(describeKey("describing"), "voiceNote.describing");
assert.equal(describeKey("failed"), "voiceNote.couldNotDescribe");
assert.equal(describeKey("none"), null);
assert.equal(inEnglish("voiceNote.describing"), "Describing…");
assert.equal(inEnglish("voiceNote.couldNotDescribe"), "Couldn't describe it");

// Copy shows for words or a description: Rust copies the description, a blank
// line, then the words.
assert.equal(hasCopy({ text: "Happy birthday!", description: null }), true);
assert.equal(hasCopy({ text: "", description: "A cat sings." }), true);
assert.equal(hasCopy({ text: " ", description: null }), false);
assert.equal(hasCopy({ text: null, description: "  " }), false);

// "No words in this sticker" only when nothing else stands in their place.
assert.equal(
  showsNoWords({ text: "", description: null, describe: "none" }),
  true,
);
assert.equal(
  showsNoWords({ text: "", description: "A cat sings.", describe: "none" }),
  false,
);
assert.equal(
  showsNoWords({ text: "", description: null, describe: "describing" }),
  false,
);
// A failed description leaves the item as it was: no words, and it says so.
assert.equal(
  showsNoWords({ text: "", description: null, describe: "failed" }),
  true,
);
assert.equal(
  showsNoWords({ text: "Hola", description: null, describe: "none" }),
  false,
);

console.log("voiceNote: all tests passed");

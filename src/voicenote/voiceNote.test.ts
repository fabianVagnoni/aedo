import assert from "node:assert/strict";
import type { NoteState } from "@/bindings";
import en from "../i18n/locales/en/translation.json";
import { formatLength, showsTip, stateKey } from "./voiceNote";

// Lengths read like WhatsApp's own: m:ss, then h:mm:ss past an hour.
assert.equal(formatLength(7), "0:07");
assert.equal(formatLength(94), "1:34");
assert.equal(formatLength(3723), "1:02:03");
assert.equal(formatLength(0), "0:00");
assert.equal(formatLength(600), "10:00");
assert.equal(formatLength(3600), "1:00:00");

// Every state has its own key, and each one is in the English locale.
const states: Record<NoteState["state"], string> = {
  saving: "voiceNote.state.saving",
  not_saved: "voiceNote.state.notSaved",
  waiting: "voiceNote.state.waiting",
  transcribing: "voiceNote.state.transcribing",
  done: "voiceNote.state.done",
  failed: "voiceNote.state.failed",
  model_not_ready: "voiceNote.state.modelNotReady",
  too_long: "voiceNote.state.tooLong",
};
for (const [state, key] of Object.entries(states)) {
  assert.equal(stateKey(state as NoteState["state"]), key);
  const text = key
    .split(".")
    .reduce<unknown>(
      (node, part) => (node as Record<string, unknown>)?.[part],
      en,
    );
  assert.equal(typeof text, "string", `${key} is missing in English`);
}

// The download popup tip shows under a note's text: only on a done note that
// carries it (a retry from History makes it wait again for a while).
const done: NoteState = { state: "done" };
assert.equal(showsTip({ tip: true, state: done }), true);
assert.equal(showsTip({ tip: false, state: done }), false);
assert.equal(showsTip({ tip: true, state: { state: "waiting" } }), false);
assert.equal(typeof en.voiceNote.downloadTip, "string");
assert.equal(typeof en.voiceNote.gotIt, "string");

console.log("voiceNote: all tests passed");

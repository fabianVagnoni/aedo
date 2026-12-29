import { expect, test } from "bun:test";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { VoiceNote } from "@/bindings";
import { cardHeight, driveCard, installBackend } from "./backend";

const NOTE: VoiceNote = {
  id: 1,
  app: "whatsapp",
  kind: "voice_note",
  length_secs: 124,
  state: { state: "done" },
  text: "Total, que la cena es a las nueve.",
  description: null,
  describe: "none",
  tip: false,
};
const HEADER = 97;
const WITH_TEXT = 300;

const report = (height: number) =>
  invoke("voice_notes_card_height", { height });

Object.assign(globalThis, { window: globalThis });

test("a card that measures itself before it has drawn the text is not done", async () => {
  installBackend();
  await listen<{ notes: VoiceNote[] }>("voice-notes-changed", ({ payload }) => {
    // Its size observer or a change of language gets there first.
    void report(HEADER);
    setTimeout(() => {
      // Then React draws the new list, and the card reports that.
      if (payload.notes[0].state.state === "done") void report(WITH_TEXT);
    }, 5);
  });
  await driveCard(NOTE);
  expect(cardHeight()).toBe(WITH_TEXT);
});

test("the card gets the note as it is", async () => {
  installBackend();
  let got: VoiceNote | undefined;
  await listen<{ notes: VoiceNote[] }>("voice-notes-changed", ({ payload }) => {
    got = JSON.parse(JSON.stringify(payload.notes[0]));
    void report(WITH_TEXT);
  });
  await driveCard(NOTE);
  expect(got).toEqual(NOTE);
});

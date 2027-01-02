import { expect, test } from "bun:test";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { VoiceNote } from "@/bindings";
import { cardHeight, driveCard, installBackend, primeCard } from "./backend";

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

test("a card that ends up with the list it asked for itself is done too", async () => {
  installBackend();
  primeCard(NOTE);
  const asked = invoke<VoiceNote[]>("voice_notes_list");
  await listen("voice-notes-changed", () => {
    // Both lists arrive before React draws, and the one it asked for wins.
    void asked.then(([mine]) => {
      if (mine.state.state === "done") void report(WITH_TEXT);
    });
  });
  const done = driveCard(NOTE).then(() => "drawn");
  const late = new Promise((resolve) =>
    setTimeout(resolve, 300, "still waiting"),
  );
  expect(await Promise.race([done, late])).toBe("drawn");
  expect(cardHeight()).toBe(WITH_TEXT);
});

test("what an earlier card showed says nothing about a new one", async () => {
  installBackend();
  await listen<{ notes: VoiceNote[] }>("voice-notes-changed", ({ payload }) => {
    if (payload.notes[0].state.state === "done") void report(WITH_TEXT);
  });
  await driveCard(NOTE);
  // The film goes to the next shot, with a card of its own.
  installBackend();
  await listen<{ notes: VoiceNote[] }>("voice-notes-changed", ({ payload }) => {
    void report(HEADER);
    setTimeout(() => {
      if (payload.notes[0].state.state === "done") void report(WITH_TEXT);
    }, 5);
  });
  await driveCard(NOTE);
  expect(cardHeight()).toBe(WITH_TEXT);
});

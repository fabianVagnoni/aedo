import assert from "node:assert/strict";
import { formatKeyCombination, getKeyName, sameBinding } from "./keyboard";

const keyboardEvent = (value: { code?: string; key?: string }): KeyboardEvent =>
  value as KeyboardEvent;

const compoundKeys = [
  ["ScrollLock", "scrolllock", "Scroll Lock"],
  ["CapsLock", "capslock", "Caps Lock"],
  ["NumLock", "numlock", "Num Lock"],
  ["PageUp", "pageup", "Page Up"],
  ["PageDown", "pagedown", "Page Down"],
  ["PrintScreen", "printscreen", "Print Screen"],
] as const;

for (const [code, stored, displayed] of compoundKeys) {
  assert.equal(getKeyName(keyboardEvent({ code })), stored);
  assert.equal(formatKeyCombination(stored, "linux"), displayed);
}

assert.equal(getKeyName(keyboardEvent({ key: "CapsLock" })), "capslock");
assert.equal(
  getKeyName(keyboardEvent({ code: "AudioVolumeUp" })),
  "audiovolumeup",
);

// The Windows key is stored as "super" and shown as "Win" on Windows.
assert.equal(formatKeyCombination("ctrl+super", "windows"), "Ctrl + Win");
assert.equal(formatKeyCombination("ctrl+super", "linux"), "Ctrl + Super");
assert.equal(formatKeyCombination("", "windows"), "");

// Reset shows only when a shortcut isn't its default: the same keys in any
// order or case are the same shortcut.
assert.equal(sameBinding("ctrl+super", "ctrl+super"), true);
assert.equal(sameBinding("super+ctrl", "Ctrl+Super"), true);
assert.equal(sameBinding("ctrl+super", "alt+super"), false);
assert.equal(sameBinding("ctrl+super", "ctrl+super+space"), false);
assert.equal(sameBinding("", ""), true);

console.log("keyboard: all assertions passed");

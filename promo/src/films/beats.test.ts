import { expect, test } from "bun:test";
import { readMs, shot } from "../kit/timing";
import { A } from "../takes/a";
import { B } from "../takes/b";
import { beatsA } from "./a/beats";
import { cuesA } from "./a/sound";
import { WIDE_A } from "./a/layout";
import { LINES_A, timelineA } from "./a/timeline";
import { beatsB } from "./b/beats";
import { cuesB } from "./b/sound";
import { CARD_B, LINES_B, timelineB } from "./b/timeline";

const within = (ms: number, s: { fromMs: number; toMs: number }) =>
  ms >= s.fromMs && ms <= s.toMs;

test("the wait counts from the last key, as it was measured", () => {
  const beats = beatsA(A);
  expect(beats.keys).toHaveLength(3);
  expect(beats.landMs - beats.keys[2]).toBe(A.waitMs);
  expect(beats.landMs).toBe(shot(timelineA(A), "land").fromMs);
});

test("the last line can be read once the scroll stops", () => {
  const { scrollTo, underlineTo } = beatsA(A);
  const end = shot(timelineA(A), "end");
  expect(end.toMs - scrollTo).toBeGreaterThanOrEqual(2700);
  expect(underlineTo).toBeLessThan(end.toMs - 1500);
});

test("the answer is typed, sent, and left long enough to read", () => {
  const { click, typing, send } = beatsA(A);
  const reply = shot(timelineA(A), "reply");
  expect(typing).toHaveLength("A las nueve, perfecto.".length);
  expect(typing[0]).toBeGreaterThan(click);
  expect(send).toBeGreaterThan(typing.at(-1)!);
  expect(reply.toMs - send).toBeGreaterThanOrEqual(1500);
});

test("the question is seen before the pointer pulls the eye away", () => {
  const { pointerFrom, pointerTo, keys } = beatsA(A);
  expect(pointerFrom).toBeGreaterThanOrEqual(600);
  // The keys act on the message under it, so it is there first.
  expect(keys[0] - pointerTo).toBeGreaterThanOrEqual(100);
});

test("the reply gives back the hour in the message", () => {
  // Typed by the film, so nothing else would notice another hour.
  const [hour] = LINES_A.reply.toLowerCase().split(",");
  expect(A.answer.toLowerCase()).toContain(hour);
});

test("the selection is done before the keys go down, however slow the voice", () => {
  for (const readDelayMs of [250, 750, 1370]) {
    const { selectTo, readKeys, readTap, readVoice } = beatsB({
      ...B,
      readDelayMs,
    });
    expect(readKeys[0]).toBeGreaterThan(selectTo + 200);
    expect(readVoice - readTap).toBe(readDelayMs);
  }
});

test("the pointer is on the reply box when it clicks", () => {
  const { replyBox } = WIDE_A.chat;
  const { inBox } = WIDE_A;
  if (!replyBox || !inBox) throw new Error("the wide film has a reply");
  expect(inBox.x).toBeGreaterThan(replyBox.left + replyBox.width / 2);
  expect(inBox.x).toBeLessThan(replyBox.left + replyBox.width);
  expect(inBox.y).toBeGreaterThan(replyBox.top);
  expect(inBox.y).toBeLessThan(replyBox.top + replyBox.height);
  const { toBoxFrom, click } = beatsA(A);
  expect(toBoxFrom).toBe(shot(timelineA(A), "reply").fromMs);
  expect(click - toBoxFrom).toBe(500);
});

test("Aedo starts to read as long after the tap as it really did", () => {
  const beats = beatsB(B);
  const t = timelineB(B);
  expect(beats.readVoice).toBe(shot(t, "read").fromMs);
  expect(beats.readVoice - beats.readTap).toBe(B.readDelayMs);
  expect(beats.closingVoice - beats.closingTap).toBe(B.readDelayMs);
});

test("the talk keys go down with the ground and come up with the work", () => {
  const beats = beatsB(B);
  const t = timelineB(B);
  expect(beats.talkKeys[1]).toBe(shot(t, "answer").fromMs);
  expect(beats.release).toBe(shot(t, "working").fromMs);
});

test("a word drops for each one Aedo left out, inside its shot", () => {
  const { falls } = beatsB(B);
  expect(falls).toHaveLength(B.spoken.filter((w) => w.dropped).length);
  const written = shot(timelineB(B), "written");
  expect(falls.every((ms) => within(ms, written))).toBe(true);
});

test("the signature waits for Aedo to finish, and rings out", () => {
  const { closingVoice, signature } = beatsB(B);
  expect(signature).toBeGreaterThan(closingVoice + B.closingEndMs);
  expect(timelineB(B).totalMs - signature).toBeGreaterThanOrEqual(2500);
});

test("keys are in place before a finger is on them", () => {
  const beats = beatsB(B);
  const talk = beats.talkKeysMove;
  const closing = beats.closingKeysMove;
  expect(beats.talkKeys[0] - talk.inMs).toBeGreaterThanOrEqual(300);
  expect(beats.closingKeys[0] - closing.inMs).toBeGreaterThanOrEqual(300);
  // And they leave only after they have come up.
  expect(beats.readKeysMove.outMs).toBeGreaterThan(beats.readTap);
  expect(talk.outMs).toBeGreaterThan(beats.release);
});

test("the big line is read, and gone, before the next keys come in", () => {
  // Under "Select, and it's read." Ctrl and Win would look like its shortcut.
  const { lineReadEnd, talkKeysMove } = beatsB(B);
  const line = shot(timelineB(B), "lineRead");
  expect(lineReadEnd - line.fromMs).toBeGreaterThanOrEqual(
    readMs(LINES_B.lineRead),
  );
  expect(lineReadEnd).toBeLessThanOrEqual(talkKeysMove.fromMs);
});

test("B opens in the middle of something", () => {
  const { selectFrom, selectTo, readKeys } = beatsB(B);
  expect(selectFrom).toBeLessThan(0);
  expect(selectTo).toBeGreaterThan(400);
  expect(readKeys[0]).toBeGreaterThan(selectTo + 200);
  expect(readKeys[0]).toBeLessThanOrEqual(1000);
});

test("the words fall as the clean reply lands, not long after", () => {
  const { falls } = beatsB(B);
  const written = shot(timelineB(B), "written");
  expect(falls[0] - written.fromMs).toBeLessThanOrEqual(400);
});

test("the last picture is clean: no selection, no pointer", () => {
  const { closingEnd, deselect, pointerGone } = beatsB(B);
  expect(deselect).toBeGreaterThan(closingEnd);
  expect(timelineB(B).totalMs - pointerGone).toBeGreaterThanOrEqual(1500);
});

test("the pill goes when the voice stops", () => {
  const beats = beatsB(B);
  expect(beats.readEnd).toBe(beats.readVoice + B.readEndMs);
  expect(beats.closingEnd).toBe(beats.closingVoice + B.closingEndMs);
  expect(beats.signature).toBeGreaterThan(beats.closingEnd);
});

test("the end card is read before the ground changes under it", () => {
  const card = shot(timelineB(B), "card");
  expect(beatsB(B).closingTap - card.fromMs).toBeGreaterThanOrEqual(
    readMs(CARD_B),
  );
});

test("the line closes up once the last word is gone", () => {
  const { falls, closeUp } = beatsB(B);
  const written = shot(timelineB(B), "written");
  expect(closeUp.fromMs).toBeGreaterThanOrEqual(falls.at(-1)! + 400);
  // What is left is what Aedo wrote: time to see that.
  expect(written.toMs - closeUp.toMs).toBeGreaterThanOrEqual(1500);
});

test("both films say they are local, with the cloud struck out on a string", () => {
  for (const cut of ["film", "tall"] as const) {
    const a = shot(timelineA(A, cut), "safe");
    const b = shot(timelineB(B, cut), "local");
    for (const [{ fromMs, toMs }, { cloudCut, localSecond }, cues] of [
      [a, beatsA(A, cut), cuesA(A, cut)],
      [b, beatsB(B, cut), cuesB(B, cut)],
    ] as const) {
      expect(cloudCut).toBeGreaterThan(fromMs + 200);
      expect(localSecond).toBeGreaterThan(cloudCut);
      expect(toMs - localSecond).toBeGreaterThanOrEqual(2000);
      expect(
        cues.filter((c) => c.atMs === cloudCut && c.file.includes("pluck")),
      ).toHaveLength(1);
    }
  }
  expect(LINES_A.safe).toMatch(/no salen de tu ordenador.*Sin nube/);
  expect(LINES_B.local).toBe("No cloud. It works offline.");
});

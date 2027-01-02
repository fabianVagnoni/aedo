// Writes down what Aedo really does while you use it: words, waits, bars.
//   node scripts/record-take.mjs a    voice messages in WhatsApp Web
//   node scripts/record-take.mjs b    reading aloud and dictation
// Aedo must run with its debugging port open; the README has the steps.
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const PORT = 9333;
/** Aedo writes here how long after the keys each thing began. */
const LOG = join(
  process.env.LOCALAPPDATA ?? "",
  "com.localvoice.app/logs/handy.log",
);
const PAGES = {
  a: { url: "voicenote", events: ["voice-notes-changed"], shape: shapeA },
  b: {
    url: "overlay",
    events: [
      "show-overlay",
      "mic-level",
      "stream-text-event",
      "stream-phase-event",
      "hide-overlay",
    ],
    shape: shapeB,
  },
};

/** What the log says, in order: from the keys to each card, and from the keys
 *  to each voice. Its other lines are nobody's business. */
export function timesIn(log) {
  const all = (pattern) =>
    [...log.matchAll(pattern)].map(([, ms]) => Number(ms));
  return {
    cards: all(/voice notes: pick saved, (\d+) ms/g),
    voices: all(/\[read-aloud\] first audio (\d+) ms/g),
  };
}

/** The log's times for these, in order. None when it has more or fewer, since
 *  nothing says which is whose. */
const paired = (list, times) => (i) =>
  list.length === times.length && i >= 0 ? times[i] : null;

/** One take per voice message that got its text. */
export function shapeA(events, { cards } = { cards: [] }) {
  const takes = new Map();
  for (const { at, payload } of events) {
    for (const note of payload.notes) {
      const take = takes.get(note.id) ?? {
        start: at,
        progress: [],
        done: null,
        // There before anyone pressed the keys.
        old: note.state.state === "done",
        // Only a press opens a card that is still saving.
        pressed: note.state.state === "saving",
      };
      takes.set(note.id, take);
      if (take.done || take.old) continue;
      if (note.state.state === "transcribing") {
        const percent = note.state.percent ?? 0;
        if (take.progress.at(-1)?.percent !== percent) {
          take.progress.push({ atMs: at - take.start, percent });
        }
      }
      if (note.state.state === "done") {
        take.done = {
          staged: false,
          source: null,
          text: note.text,
          answer: "",
          lengthSecs: note.length_secs,
          waitMs: at - take.start,
          progress: take.progress,
        };
      }
    }
  }
  const pressed = [...takes.values()].filter((take) => take.pressed);
  const cardAt = paired(pressed, cards);
  return [...takes.values()].flatMap((take) => {
    if (!take.done) return [];
    const cardMs = cardAt(pressed.indexOf(take));
    // The page can't see the keys: its times count from the card.
    const fromKeys = (ms) => ms + (cardMs ?? 0);
    const { waitMs, progress, ...rest } = take.done;
    return {
      ...rest,
      cardMs,
      waitMs: fromKeys(waitMs),
      progress: progress.map((p) => ({ ...p, atMs: fromKeys(p.atMs) })),
    };
  });
}

/** One entry per time the pill came up. What was said, and when each word was
 *  read, can only come from the sound. */
export function shapeB(events, { voices } = { voices: [] }) {
  const sessions = [];
  let now = null;
  for (const { event, at, payload } of events) {
    if (event === "show-overlay") {
      now = {
        kind: payload,
        start: at,
        live: [],
        bars: [],
        levels: Array(16).fill(0),
      };
      sessions.push(now);
    }
    if (!now) continue;
    const atMs = at - now.start;
    if (event === "mic-level") {
      // As the pill smooths them (RecordingOverlay.tsx).
      now.levels = now.levels.map((v, i) => v * 0.7 + (payload[i] ?? 0) * 0.3);
      now.bars.push({ atMs, bars: now.levels.slice(0, 9) });
    }
    if (event === "stream-text-event") {
      const { committed, tentative } = payload;
      now.live.push({ atMs, committed, tentative });
    }
    if (event === "stream-phase-event" && payload.phase === "working") {
      now.releaseMs ??= atMs;
      now.workingKind ??= payload.kind;
    }
    if (event === "hide-overlay") now.endMs ??= atMs;
  }
  const readings = sessions.filter((s) => s.kind === "reading");
  const voiceAt = paired(readings, voices);
  return sessions
    .filter((s) => s.endMs !== undefined)
    .map((s) =>
      s.kind === "reading"
        ? {
            kind: "reading",
            delayMs: voiceAt(readings.indexOf(s)),
            shownMs: s.endMs,
          }
        : {
            kind: "dictation",
            live: s.live,
            bars: s.bars,
            releaseMs: s.releaseMs ?? s.endMs,
            workingMs: s.endMs - (s.releaseMs ?? s.endMs),
            workingKind: s.workingKind ?? null,
          },
    );
}

/** One event as the terminal shows it, without anybody's words: the terminal
 *  may be in the recording. */
export function said({ event, payload }) {
  const states = payload?.notes?.map(({ state }) =>
    [state.state, state.percent].filter((v) => v !== undefined).join(" "),
  );
  const what =
    states?.join(", ") ??
    payload?.phase ??
    (typeof payload === "string" ? payload : "");
  return `${event} ${what}`.trim();
}

async function main(kind) {
  const page = PAGES[kind];
  if (!page) {
    console.error("usage: record-take.mjs a|b");
    process.exit(2);
  }
  console.log(
    "Waiting for Aedo's window. Use the app now, Ctrl + C to finish.",
  );
  const socket = new WebSocket(await findPage(page.url));
  const events = [];
  socket.onmessage = ({ data }) => {
    const { method, params } = JSON.parse(data);
    if (method !== "Runtime.bindingCalled") return;
    const seen = JSON.parse(params.payload);
    events.push(seen);
    if (seen.event !== "mic-level") {
      console.log(seen.at - events[0].at, said(seen));
    }
  };
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = () => reject(new Error("Aedo closed the connection."));
  });
  const send = (id, method, params) =>
    socket.send(JSON.stringify({ id, method, params }));
  send(1, "Runtime.enable");
  send(2, "Runtime.addBinding", { name: "takeSeen" });
  send(3, "Runtime.evaluate", {
    expression: `(${listenInPage})(${JSON.stringify(page.events)})`,
  });
  const logged = logSize();
  console.log("Listening.");

  const finish = () => {
    const takes = page.shape(events, timesIn(logSince(logged)));
    mkdirSync("out/takes", { recursive: true });
    const stamp = new Date().toISOString().slice(0, 19).replaceAll(":", "-");
    const file = `out/takes/${kind}-${stamp}.json`;
    writeFileSync(file, JSON.stringify({ takes, events }, null, 2));
    console.log(`\n${takes.length} takes in ${file}`);
    if (takes.some((t) => t.cardMs === null || t.delayMs === null)) {
      console.log(
        "Some have no time from the keys: Aedo's log doesn't match what was seen. Don't use those.",
      );
    }
    process.exit(0);
  };
  process.on("SIGINT", finish);
  socket.onclose = finish;
}

const logSize = () => statSync(LOG, { throwIfNoEntry: false })?.size ?? 0;

/** What the log has gained since it was that long. */
function logSince(size) {
  const now = logSize();
  // Shorter than it was: Aedo has started a new one.
  return now
    ? readFileSync(LOG)
        .subarray(now < size ? 0 : size)
        .toString()
    : "";
}

/** The window may only exist after its first use. */
async function findPage(url) {
  for (;;) {
    const pages = await fetch(`http://127.0.0.1:${PORT}/json`)
      .then((r) => r.json())
      .catch(() => []);
    const found = pages.find((p) => p.url.includes(url));
    if (found) return found.webSocketDebuggerUrl;
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
}

/** Runs inside Aedo's window: listens to what its own card or pill listens to.
 *  Once: what an earlier run left there still reports, to this one now. */
export function listenInPage(names) {
  if (window.takeListening) return;
  window.takeListening = true;
  const tauri = window.__TAURI_INTERNALS__;
  for (const event of names) {
    tauri.invoke("plugin:event|listen", {
      event,
      target: { kind: "Any" },
      handler: tauri.transformCallback(({ payload }) =>
        window.takeSeen(JSON.stringify({ event, at: Date.now(), payload })),
      ),
    });
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  await main(process.argv[2]);
}

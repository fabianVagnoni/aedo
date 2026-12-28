// Writes down what Aedo really does while you use it: words, waits, bars.
//   node scripts/record-take.mjs a    voice messages in WhatsApp Web
//   node scripts/record-take.mjs b    reading aloud and dictation
// Aedo must run with its debugging port open; the README has the steps.
import { mkdirSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const PORT = 9333;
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

/** One take per voice message that got its text. */
export function shapeA(events) {
  const takes = new Map();
  for (const { at, payload } of events) {
    for (const note of payload.notes) {
      const take = takes.get(note.id) ?? {
        start: at,
        progress: [],
        done: null,
        // There before anyone pressed the keys.
        old: note.state.state === "done",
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
          final: false,
          source: null,
          text: note.text,
          lengthSecs: note.length_secs,
          waitMs: at - take.start,
          progress: take.progress,
        };
      }
    }
  }
  return [...takes.values()].flatMap((take) => take.done ?? []);
}

/** One entry per time the pill came up. What was said, and when each word was
 *  read, can only come from the sound. */
export function shapeB(events) {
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
  return sessions
    .filter((s) => s.endMs !== undefined)
    .map((s) =>
      s.kind === "reading"
        ? { kind: "reading", shownMs: s.endMs }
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
    if (!events.length) {
      const time = new Date(seen.at).toISOString().slice(11, 23);
      console.log(
        `First change at ${time} UTC. Line it up with the recording.`,
      );
    }
    events.push(seen);
    if (seen.event !== "mic-level") {
      console.log(
        seen.at - events[0].at,
        seen.event,
        JSON.stringify(seen.payload),
      );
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
  console.log("Listening.");

  const finish = () => {
    const takes = page.shape(events);
    mkdirSync("out/takes", { recursive: true });
    const stamp = new Date().toISOString().slice(0, 19).replaceAll(":", "-");
    const file = `out/takes/${kind}-${stamp}.json`;
    writeFileSync(file, JSON.stringify({ takes, events }, null, 2));
    console.log(`\n${takes.length} takes in ${file}`);
    process.exit(0);
  };
  process.on("SIGINT", finish);
  socket.onclose = finish;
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

/** Runs inside Aedo's window: listens to what its own card or pill listens to. */
function listenInPage(names) {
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

import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { commands, events, type VoiceNote } from "@/bindings";
import { syncLanguageFromSettings } from "@/i18n";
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

/** How long "Copied" (or "Couldn't copy") replaces Copy. */
const COPY_FEEDBACK_MS = 1500;

/** The card's 1px border, top and bottom: not part of the measured content. */
const BORDERS = 2;

/** How often a listening item's elapsed time is redrawn. */
const ELAPSED_TICK_MS = 500;

const quietButton =
  "shrink-0 cursor-pointer rounded-chip border border-line px-2 py-px text-label text-ink-2 transition-colors hover:bg-wash hover:text-text";

type CopyResult = { id: number; ok: boolean };

/**
 * The voice-note card: its own always-on-top window that never takes focus
 * (src-tauri/src/voice_notes/card.rs). The window is exactly as tall as this
 * content, up to 360px; past that the list scrolls. So the page reports its
 * height: the first from a layout effect, later ones as the content resizes.
 */
const VoiceNoteCard: React.FC = () => {
  const { t, i18n } = useTranslation();
  const [notes, setNotes] = useState<VoiceNote[]>([]);
  const [copied, setCopied] = useState<CopyResult | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const headerRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const countRef = useRef(0);
  const copyTimerRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    commands.voiceNotesList().then((list) => {
      if (gone) return;
      countRef.current = list.length;
      setNotes(list);
    });
    events.voiceNotesChanged
      .listen((event) => {
        const next = event.payload.notes;
        // No event says the language changed. The card shows again when its
        // list fills from empty: the moment to look.
        if (countRef.current === 0 && next.length > 0) {
          syncLanguageFromSettings();
        }
        countRef.current = next.length;
        setNotes(next);
      })
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      });
    return () => {
      gone = true;
      unlisten?.();
      window.clearTimeout(copyTimerRef.current);
    };
  }, []);

  // A listening item counts its time: the clock ticks only while one shows.
  const listening = notes.some((note) => note.state.state === "listening");
  useEffect(() => {
    if (!listening) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), ELAPSED_TICK_MS);
    return () => window.clearInterval(timer);
  }, [listening]);

  const measure = useCallback(() => {
    const header = headerRef.current;
    const list = listRef.current;
    if (!header || !list) return;
    // The list's own height, not its scroller's: the window grows to fit it.
    const height = Math.ceil(
      header.getBoundingClientRect().height +
        list.getBoundingClientRect().height +
        BORDERS,
    );
    commands.voiceNotesCardHeight(height);
  }, []);

  // Every new list: this runs even while the window is hidden, where the
  // observer below may not.
  useLayoutEffect(() => {
    measure();
  }, [measure, notes, copied, i18n.language]);

  useEffect(() => {
    const observer = new ResizeObserver(measure);
    if (headerRef.current) observer.observe(headerRef.current);
    if (listRef.current) observer.observe(listRef.current);
    return () => observer.disconnect();
  }, [measure]);

  const close = () => {
    countRef.current = 0;
    setNotes([]);
    commands.voiceNotesClose();
  };

  const copy = async (id: number) => {
    let ok = false;
    try {
      ok = (await commands.voiceNoteCopy(id)).status === "ok";
    } catch {
      // The invoke itself failed: shown as a failed copy.
    }
    window.clearTimeout(copyTimerRef.current);
    setCopied({ id, ok });
    copyTimerRef.current = window.setTimeout(
      () => setCopied(null),
      COPY_FEEDBACK_MS,
    );
  };

  const copyResult = (result: CopyResult) =>
    result.ok ? t("voiceNote.copied") : t("voiceNote.copyFailed");

  const copyLabel = (id: number) =>
    copied?.id === id ? copyResult(copied) : t("voiceNote.copy");

  /** An item's header: its kind and app, "Video from WhatsApp". */
  const header = (note: VoiceNote) =>
    t(
      kindKey(note.kind),
      note.app === "unknown"
        ? { context: "unknown" }
        : { app: t(`voiceNote.app.${note.app}`) },
    );

  /** Which note a button acts on, for screen readers: its header and length. */
  const describe = (note: VoiceNote) => {
    const app = header(note);
    return note.length_secs === null
      ? app
      : t("voiceNote.noteWithLength", {
          app,
          length: formatLength(note.length_secs),
        });
  };

  const action = (note: VoiceNote) => {
    switch (note.state.state) {
      case "listening":
        return (
          <button
            type="button"
            className={quietButton}
            aria-label={t("voiceNote.stopAria", { note: describe(note) })}
            onClick={() => commands.voiceNoteStop(note.id)}
          >
            {t("voiceNote.stop")}
          </button>
        );
      case "waiting":
      case "transcribing":
        return (
          <button
            type="button"
            className={quietButton}
            aria-label={t("voiceNote.cancelAria", { note: describe(note) })}
            onClick={() => commands.voiceNoteCancel(note.id)}
          >
            {t("voiceNote.cancel")}
          </button>
        );
      case "done":
      case "no_sound":
        // Nothing to copy without words or a description.
        if (!hasCopy(note)) return null;
        return (
          <button
            type="button"
            className={quietButton}
            aria-label={t("voiceNote.copyAria", { note: describe(note) })}
            onClick={() => copy(note.id)}
          >
            {copyLabel(note.id)}
          </button>
        );
      default:
        return null;
    }
  };

  /** What a sticker or a video looks and sounds like, above its words. */
  const description = (note: VoiceNote) =>
    note.description?.trim() ? (
      <p className="mt-1 cursor-text whitespace-pre-wrap break-words text-[14px] leading-5 italic text-text select-text">
        {note.description}
      </p>
    ) : null;

  /** "Describing…" or "Couldn't describe it", under the words. */
  const describeLine = (note: VoiceNote) => {
    const key = describeKey(note.describe);
    return key ? (
      <p className="mt-1 text-small leading-5 text-ink-2">{t(key)}</p>
    ) : null;
  };

  const body = (note: VoiceNote) => {
    const state = note.state;
    switch (state.state) {
      case "done":
        return (
          <>
            {description(note)}
            {note.text?.trim() ? (
              <p className="mt-1 cursor-text whitespace-pre-wrap break-words text-[14px] leading-5 text-text select-text">
                {note.text}
              </p>
            ) : (
              showsNoWords(note) && (
                <p className="mt-1 text-small leading-5 text-ink-2">
                  {t(noWordsKey(note.kind))}
                </p>
              )
            )}
            {describeLine(note)}
            {showsTip(note) && (
              <div className="mt-2">
                <p className="text-small leading-5 text-ink-2">
                  {t("voiceNote.downloadTip")}
                </p>
                <button
                  type="button"
                  className={`mt-1.5 block ${quietButton}`}
                  onClick={() => commands.voiceNotesTipSeen()}
                >
                  {t("voiceNote.gotIt")}
                </button>
              </div>
            )}
          </>
        );
      case "transcribing":
        return (
          <div className="mt-1">
            <p className="text-small leading-5 text-ink-2">
              {t(stateKey(state.state))}
            </p>
            <div
              role="progressbar"
              aria-label={t(stateKey(state.state))}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={state.percent}
              className="mt-1.5 h-1 overflow-hidden rounded-full bg-wash"
            >
              <div
                className="h-full rounded-full bg-logo-primary transition-[width] duration-300"
                style={{ width: `${state.percent}%` }}
              />
            </div>
          </div>
        );
      case "listening":
        return (
          <div className="mt-1">
            <p className="flex items-center gap-1.5 text-small leading-5 text-ink-2">
              <span>{t(stateKey(state.state))}</span>
              <span className="tabular-nums">
                {formatElapsed(state.since_ms, now)}
              </span>
            </p>
            <p className="text-small leading-5 text-ink-2">
              {t("voiceNote.quietBrowser")}
            </p>
          </div>
        );
      case "no_sound":
        // Described from its frames, when descriptions are on.
        return (
          <>
            {description(note)}
            <p className="mt-1 text-small leading-5 text-text">
              {t(stateKey(state.state))}
            </p>
            {describeLine(note)}
          </>
        );
      case "saving":
      case "waiting":
        return (
          <p className="mt-1 text-small leading-5 text-ink-2">
            {t(stateKey(state.state))}
          </p>
        );
      default:
        // An outcome the user has to read: in the text's own color.
        return (
          <p className="mt-1 text-small leading-5 text-text">
            {t(stateKey(state.state))}
          </p>
        );
    }
  };

  return (
    <div className="flex h-screen flex-col overflow-hidden rounded-card border border-line-strong bg-background font-ui text-text select-none">
      <div
        ref={headerRef}
        className="flex shrink-0 items-center justify-between border-b border-line ps-3 pe-1.5 py-1.5"
      >
        <h1 className="text-label font-semibold leading-5 text-ink-2">
          {t("voiceNote.title")}
        </h1>
        <button
          type="button"
          aria-label={t("voiceNote.close")}
          title={t("voiceNote.close")}
          className="grid size-6 cursor-pointer place-items-center rounded-chip text-ink-2 transition-colors hover:bg-wash hover:text-text"
          onClick={close}
        >
          <X size={14} strokeWidth={2} aria-hidden />
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <ul ref={listRef} className="divide-y divide-line">
          {notes.map((note) => (
            <li key={note.id} className="px-3 py-2.5">
              <div className="flex min-h-6 items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-1.5 text-label leading-5 text-ink-2">
                  <span className="truncate">{header(note)}</span>
                  {note.length_secs !== null && (
                    <>
                      <span
                        aria-hidden
                        className="size-[3px] shrink-0 rounded-full bg-current opacity-70"
                      />
                      <span className="tabular-nums">
                        {formatLength(note.length_secs)}
                      </span>
                    </>
                  )}
                </div>
                {action(note)}
              </div>
              {body(note)}
            </li>
          ))}
        </ul>
      </div>
      {/* Copy's result: the button's own label names the note instead. */}
      <span className="sr-only" aria-live="polite">
        {copied && copyResult(copied)}
      </span>
    </div>
  );
};

export default VoiceNoteCard;

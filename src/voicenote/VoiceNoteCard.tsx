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
import { formatLength, stateKey } from "./voiceNote";

/** How long "Copied" (or "Couldn't copy") replaces Copy. */
const COPY_FEEDBACK_MS = 1500;

/** The card's 1px border, top and bottom: not part of the measured content. */
const BORDERS = 2;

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
  const headerRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const shownRef = useRef(0);
  const copyTimerRef = useRef<number | undefined>(undefined);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    commands.voiceNotesList().then((list) => {
      if (!gone) setNotes(list);
    });
    events.voiceNotesChanged
      .listen((event) => {
        setNotes(event.payload.notes);
        // No event says the language changed; a new list is the moment to look.
        syncLanguageFromSettings();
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

  // A card left with nothing on it closes, the way × does: every item it had
  // was cancelled, or went away on its own.
  useEffect(() => {
    if (shownRef.current > 0 && notes.length === 0) {
      commands.voiceNotesClose();
    }
    shownRef.current = notes.length;
  }, [notes]);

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
    // Cleared here, so the empty list that follows doesn't close it twice.
    shownRef.current = 0;
    setNotes([]);
    commands.voiceNotesClose();
  };

  const copy = async (id: number) => {
    const result = await commands.voiceNoteCopy(id);
    window.clearTimeout(copyTimerRef.current);
    setCopied({ id, ok: result.status === "ok" });
    copyTimerRef.current = window.setTimeout(
      () => setCopied(null),
      COPY_FEEDBACK_MS,
    );
  };

  const copyLabel = (id: number) => {
    if (copied?.id !== id) return t("voiceNote.copy");
    return copied.ok ? t("voiceNote.copied") : t("voiceNote.copyFailed");
  };

  const action = (note: VoiceNote) => {
    switch (note.state.state) {
      case "waiting":
      case "transcribing":
        return (
          <button
            type="button"
            className={quietButton}
            onClick={() => commands.voiceNoteCancel(note.id)}
          >
            {t("voiceNote.cancel")}
          </button>
        );
      case "done":
        return (
          <button
            type="button"
            className={quietButton}
            onClick={() => copy(note.id)}
          >
            {copyLabel(note.id)}
          </button>
        );
      default:
        return null;
    }
  };

  const body = (note: VoiceNote) => {
    const state = note.state;
    switch (state.state) {
      case "done":
        return (
          <p
            aria-label={t(stateKey(state.state))}
            className="mt-1 cursor-text whitespace-pre-wrap break-words text-[14px] leading-5 text-text select-text"
          >
            {note.text}
          </p>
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
                  <span className="truncate">
                    {t(`voiceNote.app.${note.app}`)}
                  </span>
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
    </div>
  );
};

export default VoiceNoteCard;

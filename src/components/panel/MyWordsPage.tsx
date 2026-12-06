import React, { useCallback, useEffect, useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { commands } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { notify } from "@/stores/noticeStore";
import { isComposingKeyEvent } from "@/lib/utils/keyboard";
import { Tag } from "../shared/Tag";
import { Button } from "../ui/Button";
import { Input } from "../ui/Input";
import { Tooltip } from "../ui/Tooltip";
import {
  MAX_USED_WORDS,
  addWord,
  displayOrder,
  isUsedWord,
  learnedToShow,
  removeWord,
} from "./myWords";

/** A row's remove button: the same × for the person's words and learned ones. */
const RemoveButton: React.FC<{ label: string; onClick: () => void }> = ({
  label,
  onClick,
}) => (
  <button
    type="button"
    onClick={onClick}
    aria-label={label}
    title={label}
    className="grid size-[32px] flex-none cursor-pointer place-items-center rounded-lg text-ink-2 hover:bg-wash hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
  >
    <X size={16} />
  </button>
);

/**
 * My words: names and terms dictation should spell right, kept in the
 * `custom_words` setting. Newest first, each with a remove button. Below them,
 * the words learned from the screen (the backend owns those), tagged "learned";
 * removing one blocks it from being learned again.
 */
export const MyWordsPage: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const words = getSetting("custom_words") ?? [];
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<"invalid" | "duplicate" | null>(null);
  // Input is a plain function component, so reach its element through the row.
  const row = useRef<HTMLDivElement>(null);
  const errorId = useId();
  const [learned, setLearned] = useState<string[]>([]);
  const shownLearned = learnedToShow(words, learned);

  const refreshLearned = useCallback(async () => {
    try {
      setLearned(await commands.listLearnedWords());
    } catch {
      // Keep what is shown; the next refresh tries again.
    }
  }, []);

  useEffect(() => {
    void refreshLearned();
  }, [refreshLearned]);

  const removeLearned = async (word: string) => {
    try {
      const result = await commands.removeLearnedWord(word);
      if (result.status === "error") {
        notify({ title: t("settings.panel.learnedRemoveFailed") });
      }
    } finally {
      await refreshLearned();
    }
  };

  const add = () => {
    if (!draft.trim()) return;
    const result = addWord(words, draft);
    if (result.error) {
      setError(result.error);
      return;
    }
    setError(null);
    setDraft("");
    void updateSetting("custom_words", result.list);
    row.current?.querySelector("input")?.focus();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (isComposingKeyEvent(e.nativeEvent)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      add();
    }
  };

  return (
    <div className="flex w-full flex-col gap-3">
      <div className="space-y-2">
        <div ref={row} className="flex items-stretch gap-2">
          <Input
            type="text"
            value={draft}
            onChange={(e) => {
              setDraft(e.target.value);
              setError(null);
            }}
            onKeyDown={onKeyDown}
            placeholder={t("settings.panel.myWordsPlaceholder")}
            aria-label={t("settings.panel.myWordsPlaceholder")}
            aria-invalid={error !== null}
            aria-describedby={error ? errorId : undefined}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            className="min-w-0 flex-1"
          />
          <Button
            onClick={add}
            disabled={!draft.trim()}
            variant="primary"
            size="md"
            className="flex-none"
          >
            {t("settings.panel.myWordsAdd")}
          </Button>
        </div>
        {error && (
          <p id={errorId} role="alert" className="px-1 text-xs text-error">
            {t(
              error === "invalid"
                ? "settings.panel.myWordsInvalid"
                : "settings.panel.myWordsDuplicate",
            )}
          </p>
        )}
      </div>

      {words.length === 0 && shownLearned.length === 0 ? (
        <p className="px-4 py-4 text-center text-sm text-balance text-ink-2">
          {t("settings.panel.myWordsEmpty")}
        </p>
      ) : (
        <>
          {words.length > MAX_USED_WORDS && (
            <p className="px-1 text-xs text-ink-3">
              {t("settings.panel.myWordsOverflow")}
            </p>
          )}
          <ul className="m-0 list-none divide-y divide-line overflow-hidden rounded-lg border border-line bg-background p-0">
            {displayOrder(words).map((word) => {
              const used = isUsedWord(word);
              return (
                <li
                  key={word}
                  className="flex min-h-[44px] items-center gap-2 py-1 ps-4 pe-2"
                >
                  <span className="min-w-0 flex-1">
                    <span
                      className={`block truncate text-sm font-medium ${used ? "" : "text-ink-3"}`}
                      title={word}
                    >
                      {word}
                    </span>
                    {!used && (
                      <span className="block truncate text-xs text-ink-3">
                        {t("settings.panel.myWordsUnused")}
                      </span>
                    )}
                  </span>
                  <RemoveButton
                    label={t("settings.panel.myWordsRemove", { word })}
                    onClick={() =>
                      void updateSetting(
                        "custom_words",
                        removeWord(words, word),
                      )
                    }
                  />
                </li>
              );
            })}
            {shownLearned.map((word) => (
              <li
                key={`learned:${word}`}
                className="flex min-h-[44px] items-center gap-2 py-1 ps-4 pe-2"
              >
                <span className="flex min-w-0 flex-1 items-center gap-2">
                  <span
                    className="block min-w-0 truncate text-sm font-medium"
                    title={word}
                  >
                    {word}
                  </span>
                  <Tooltip text={t("settings.panel.learnedTooltip")}>
                    <Tag>{t("settings.panel.learnedTag")}</Tag>
                  </Tooltip>
                </span>
                <RemoveButton
                  label={t("settings.panel.myWordsRemove", { word })}
                  onClick={() => void removeLearned(word)}
                />
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
};

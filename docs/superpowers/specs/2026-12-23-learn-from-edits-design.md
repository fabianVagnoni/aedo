# Learning words from edits after a paste (issue #4)

Status: approved by the lead, 2026-12-23 (the owner delegated the decisions).

## Why

The corrector fixes a listed term only when the decoder's words sound or are spelled like it. Some
misses never will: kubectl heard as "Cube Control", Typesense as "type sense", Iratxe as "Hirache".
The benchmark names learning from the user's own edits as the remedy for those miss classes
(docs/benchmarks/vocabulary.md, "Remedies"). When the person fixes such a word by hand right after
the paste, that edit is the best evidence there is: they wrote the term and showed what it was heard
as.

## Goals

- After a dictation is pasted, notice when the person replaces a few of the pasted words with a rare
  word or name, and learn it: the word becomes a learned word, and what was pasted becomes its
  alias, so the next dictation writes the word.
- Same opt-in, exclusions and privacy as screen words.

## Non-goals

- Learning from edits anywhere but the dictation just pasted, or after the person left the field.
- Learning common words, rewordings or deletions.
- A review step before learning. Learned words already show in My words with the "learned" tag,
  where removing one blocks it, and its alias goes with it.

## Anti-goals

- Keeping or logging any of the field's text. Only the learned word and its alias outlive the watch,
  in `vocabulary.json`, as learned words already do.
- Slowing a dictation or typing down. The watch reads on its own thread, about once a second.

## Decisions

1. **Switch.** Part of "Use words on screen": it is the opt-in for reading the screen, and this
   reads the field the dictation went into. The panel's description says so. No new setting.
2. **When.** After a typed dictation paste (`on_dictation_typed`), when the paste went into a field
   capture may read: not excluded, not a password field, not a private window.
3. **The watch.** A thread of its own reads the focused element through UI Automation 0.3 s after
   the paste, then every 0.5 s (a chat field empties on Enter, so the last read before it must be
   recent), for up to 60 s. It reads up to 2,000 characters each side of the caret through the
   text pattern only: a value alone doesn't say where the caret is. A password field is never
   read. It stops early when focus leaves that element or its window, the paste is gone, or the
   next dictation is pasted; it then judges the last read that still held the paste.
4. **Locating the paste.** At the first read, the text before the caret must end with the pasted
   text (whitespace aside); otherwise the watch ends. Up to 40 characters before it and after the
   caret are kept as anchors, in memory, for the watch only. A later read where the anchors are
   gone, or that keeps less than half the pasted words, ends the watch.
5. **What counts as a correction.** At the end of the watch, the text between the anchors is
   aligned with the pasted words (ignoring case, accents and sentence punctuation). A correction is
   a run of 1 to 3 pasted words replaced by 1 to 3 words, where the new words are a valid term
   (`normalize_term`), neither one common word nor several, not in My words, not blocked, differ
   from the old ones other than in case and accents, and spell or sound like them (within 0.5 of
   the longer in spelling or Double Metaphone distance: "cube control" to kubectl is a fix, "the
   tool" to Terraform a rewording). A joined or camel-case compound of common words (TypeSense)
   may be learned: the person wrote it. Words only added or deleted are no correction. More than 2
   replaced runs means the person rewrote the text: nothing is learned.
6. **What is learned.** The new term becomes a learned word at once (an edit is direct evidence,
   unlike a screen sighting). The pasted words, folded, become its alias, unless they are one
   common word ("mark" for Marek would rewrite every "mark"). A word already learned gains the
   alias; a word keeps its newest 3; an alias belongs to the word it was last given to.
7. **Using the alias.** Every learned word's aliases are written as the word before the corrector
   runs, in the transcript and in the live preview: whole words, ignoring case and accents, with
   only whitespace between them. An alias lives in its word's entry, so it goes when the word is
   removed. (Planned as "only aliases of terms in the dictation's list"; a separate pass over all
   learned words needs no change to the corrector's many callers, and learned words are in every
   list that has room.)
8. **Privacy and logs.** Logs hold counts, times and a fixed reason only. The field's text lives
   in memory for the watch's 60 s at most.

## Approaches considered

- **Watch the field (chosen).** Works in any app capture can read; reuses capture's reading.
- **Keyboard hook.** Sees keystrokes, not text: can't tell what replaced what, and reads every key
  the person types, which is far more than this needs.
- **Ask in a pop-up** ("Learn kubectl?"). An interruption at every fix; the learned tag in My words
  already lets the person undo.

## Left to the builder

The alignment, the exact poll timing and the on-device test, within the decisions above.

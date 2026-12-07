# Custom Vocabulary and Screen Words Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** names and jargon come out spelled right in dictation. The words come from a user list, from the app being dictated into, from recently seen words, and from learned words. Everything stays local, and correct words are never damaged.

**Architecture:**

- **Module.** A new `src-tauri/src/vocabulary/` module owns term rules, the phonetic corrector, the per-dictation ticket, UIA capture, extraction, recently seen words and learning.
- **Upstream hooks.** Upstream files get small hooks only:
  - the ticket is threaded through the transcription manager;
  - the corrector replaces Handy's fuzzy `apply_custom_words`;
  - the actions call `begin`, `take_ticket` and `on_dictation_typed`.
- **Frontend.** One new panel sub-page ("My words") and one switch.

**Tech Stack:**

- Rust (Tauri 2), `windows` 0.61 UIA, the `rphonetic` crate (Apache-2.0, Double Metaphone) and transcribe-cpp 0.5.0.
- React/TS with zustand and i18next, and Bun scripts.
- The Kokoro fixture venv (`.bench/venv`).

**Spec:** `docs/superpowers/specs/2026-12-06-custom-vocabulary-design.md` (revision 3). Read sections 3, 5 and 7 before any task.

## Global Constraints

- **Code placement.** Fork code goes in our own modules. A hook in an upstream file is at most a few lines, and upstream code is never renamed or reformatted (AGENTS.md).
- **Commits.** One minimal feature per commit, with a conventional prefix and the why in the message. Every commit ends with:
  ```
  Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_012kw6oeZT56z9PrZnNXtWk2
  ```
- **Privacy.**
  - Never log captured text, terms, or app or executable names. Log counts and times only.
  - No new network calls in the app.
  - No clipboard use, no keys sent and no focus changes in capture.
- **Valid term.** 1–40 characters after trimming and collapsing whitespace. Only ASCII letters, the Latin-1 and Latin Extended-A letters, digits, space and `- _ . '`. At least one letter.
- **List caps.**
  - Active list: 100 terms total. Screen words: 20 reserved slots. Recently seen: 15 reserved slots.
  - Recently seen memory: 50 terms, 4 h expiry.
  - Learned words: 200. Blocked hashes: 500. Recent pasted texts: 20.
- **Capture budgets.**
  - 150 ms after the press, or the capture is dropped.
  - Visible-text walk: 300 elements, 20,000 characters, 120 ms.
  - Focused field: 2,000 characters on each side of the caret. `ValuePattern` fallback: 4,000 characters.
  - A worker stuck for 5 s is abandoned.
- **Builds.** Build at low priority with `-j 6`:
  ```
  Start-Process cargo ... -PassThru; $p.PriorityClass='BelowNormal'
  ```
  Shell setup:
  - PATH needs `C:\Users\Usuario\.cargo\bin` and the VS BuildTools CMake bin.
  - `VULKAN_SDK=C:\VulkanSDK\1.4.363.0`.
  - Bun is at `%LOCALAPPDATA%\Microsoft\WinGet\Packages\Oven-sh.Bun_Microsoft.Winget.Source_8wekyb3d8bbwe\bun-windows-x64\bun.exe`.
- **Hands off the owner's desktop.**
  - The owner may be using the laptop: no key injection, no audio out, no focus stealing, no touching the live clipboard.
  - Don't kill the Vite dev server on port 1420.
  - Screenshots are window-only.
- **Before every commit:** `bun run format`, `bun run lint`, `bun run check:translations`, and `cargo test --lib` for the touched module.
- **Translations.** New UI strings go in `en` and `es` with real text. The other 27 locales get the English text, because `check:translations` requires identical key sets.

## Review Focus

1. **A dictation with no list words.** The output must be byte-identical to today's. Pinned in Task 4 by `no_terms_changes_nothing` and in Task 6 by the control clips.
2. **Mixed-language speech.** An English term inside Spanish speech ("el modelo Quen") is corrected. A Spanish common word that sounds like an English term is not. Pinned in Task 3.
3. **Punctuation and casing around a corrected span.** "Pagnoni, please." becomes "Vagnoni, please." Quotes and the sentence-final period are kept. Pinned in Task 3.
4. **Toggling the switch or cancelling while a capture is in flight.** No stale words reach the next dictation, and no panic. Pinned in Task 9 and Task 10.
5. **The user and learning editing words at the same time.** Neither change is lost. Pinned in Task 12.

---

## File structure

| File                                                             | Responsibility                                                                |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `src-tauri/src/vocabulary/mod.rs`                                | Module root, public API re-exports, Tauri state `VocabularyState`             |
| `src-tauri/src/vocabulary/terms.rs`                              | Valid terms, folding, common-word lists, spoken parts, all-common compounds   |
| `src-tauri/src/vocabulary/phonetic.rs`                           | English (Double Metaphone) and Spanish phonetic keys                          |
| `src-tauri/src/vocabulary/correct.rs`                            | The corrector                                                                 |
| `src-tauri/src/vocabulary/active.rs`                             | `Ticket`, `begin` / `take_ticket` / `on_cancel`, list assembly per model kind |
| `src-tauri/src/vocabulary/extract.rs`                            | Rare words from captured text (pure)                                          |
| `src-tauri/src/vocabulary/capture.rs`                            | Windows UIA capture worker, exclusions (`#[cfg(windows)]`)                    |
| `src-tauri/src/vocabulary/memory.rs`                             | Recently seen words and recent pasted texts (in memory)                       |
| `src-tauri/src/vocabulary/learn.rs`                              | `vocabulary.json`: learned words, salted block hashes, commands               |
| `src-tauri/src/vocabulary/bench.rs`                              | On-device ignored evaluation and over-correction runs (`#[cfg(test)]`)        |
| `src-tauri/resources/common_words_en.txt`, `common_words_es.txt` | Top 30,000 words each (wordfreq, CC-BY-SA 4.0)                                |
| `scripts/make_common_words.py`                                   | Generates the two lists from wordfreq 3.1.1                                   |
| `scripts/make_vocab_fixtures.py`, `scripts/vocab_fixtures.json`  | Evaluation clips, and the checked-in manifest                                 |
| `scripts/get_overcorrection_corpus.py`                           | Tatoeba snapshot into `.bench/vocab/`                                         |
| `src/components/panel/MyWordsPage.tsx`                           | "My words" sub-page                                                           |
| `src/components/settings/ScreenWordsToggle.tsx`                  | The switch                                                                    |
| `docs/benchmarks/vocabulary.md`                                  | Method, results, cap and threshold decisions, capture costs                   |

The module root is declared in `lib.rs` as `mod vocabulary;`. It is not `pub`: evaluation runs as ignored tests inside the crate, so nothing has to be public.

---

## Stage S1: My words and the corrector

### Task 1: Term rules and common-word lists

**Files:**

- Create: `scripts/make_common_words.py`, `src-tauri/resources/common_words_en.txt`, `src-tauri/resources/common_words_es.txt`, `src-tauri/src/vocabulary/mod.rs`, `src-tauri/src/vocabulary/terms.rs`
- Modify: `src-tauri/src/lib.rs` (add `mod vocabulary;`), `THIRD_PARTY_NOTICES.md` (wordfreq data row and section, under "Shipped in the installer")

**Interfaces:**

- Produces, in `terms.rs`:
  - `pub fn normalize_term(raw: &str) -> Option<String>`: trims and collapses whitespace. Returns `None` if the result is not a valid term.
  - `pub fn fold(s: &str) -> String`: lowercase with accents removed (á→a, ñ→n, ü→u, ç→c and so on).
  - `pub fn is_common(word: &str) -> bool`: `fold(word)` is in either list.
  - `pub fn spoken_parts(term: &str) -> Vec<String>`: splits camelCase, PascalCase (keeping acronym runs: `HTTPServer` gives `["HTTP", "Server"]`), snake_case, kebab-case, dots and spaces. Parts are returned as written.
  - `pub fn is_all_common_compound(term: &str) -> bool`.
- The lists are embedded with `include_str!` and parsed once into a `LazyLock<HashSet<String>>` per language. Each list is about 300 KB, so they are embedded rather than read as resources at runtime. The file under `resources/` is still the source of truth and ships for license visibility.

- [ ] **Step 1:** Write `scripts/make_common_words.py`.
  - Runs with `.bench/venv` and `-I`, with wordfreq 3.1.1 installed from a pinned, hashed requirement added to `scripts/requirements-fixtures.txt`.
  - Writes `top_n_list(lang, 30000)` for `en` and `es`, each word passed through the same `fold`: NFKD, drop combining marks, lowercase. Lines are deduplicated and sorted by rank. A header comment line gives the source and license.
  - Run it and commit the two lists.
- [ ] **Step 2:** Write the failing tests in `terms.rs`:
  - `normalize_term_rejects_invalid`: `"  Zyphrex  "` → `Some("Zyphrex")`; `"a  b"` → `Some("a b")`; `""`, `"123"`, `"名前"`, `"x".repeat(41)`, `"<|endoftext|>"` and `"hi🙂"` → `None`.
  - `fold_strips_accents_and_case`: `fold("Núñez Ü")` → `"nunez u"`.
  - `common_words_cover_both_languages`: `is_common("tag")`, `is_common("Data")`, `is_common("tiempo")` and `is_common("Rápido")` are true; `is_common("zyphrex")` and `is_common("okonkwo")` are false.
  - `spoken_parts_split_identifiers`: `useEffect` → `["use", "Effect"]`; `PanelApp` → `["Panel", "App"]`; `bench_stt` → `["bench", "stt"]`; `HTTPServer` → `["HTTP", "Server"]`; `Halcyra Health` → `["Halcyra", "Health"]`.
  - `all_common_compounds_are_recognized`: `getData`, `TODO`, `panel app` and `isOpen` → true; `Brightloom`, `useZyphrex` and `Halcyra Health` → false. README is left out: it is one part, so it is common only if "readme" is in the list.
  - `names_in_frequency_lists_are_common`: `is_common("Xavier")` is true. This documents that the "leaves alone" Xavier case relies on it. If wordfreq's top 30k lacks it, replace the assertion with the observed value and move the Xavier case in Task 3 to a known-homophone note.
- [ ] **Step 3:** Run `cargo test --lib vocabulary::terms`. Expected: compile failure, or the tests fail.
- [ ] **Step 4:** Implement `terms.rs` and `mod.rs`. `mod.rs` declares the submodules as they land.
- [ ] **Step 5:** Run `cargo test --lib vocabulary::terms`. Expected: PASS.
- [ ] **Step 6:** Commit: `feat(vocabulary): term rules and English/Spanish common-word lists`. Include the THIRD_PARTY_NOTICES entry: wordfreq data, CC-BY-SA 4.0, Robyn Speer and contributors, the link, "used to tell common words from names".

### Task 2: Phonetic keys

**Plan decision, after review.** English Double Metaphone keys only, with no separate Spanish key.

- **Why.** The plan reviewer computed both:
  - Spanish keys added false matches ("Bagnoli" → Vagnoni) and the rules as drafted broke three of their own equalities.
  - English keys alone already fix every Spanish spike case except Cifrex, which no key fixes at the 0.5 spelling limit.
- **Spec 5.7.3 allows this.** It keeps both languages only if Spanish recall improves without new false corrections. Here it is settled by review evidence instead of by building the variant.
- **Recorded** in the benchmark document as a deviation, to revisit with the real-voice clips.

**Files:**

- Create: `src-tauri/src/vocabulary/phonetic.rs`
- Modify: `src-tauri/Cargo.toml` (`rphonetic = "4.0.2"`, default features off if that drops nothing we need)

**Interfaces:**

- Produces:
  - `pub fn english_keys(word: &str) -> (String, String)`: Double Metaphone primary and alternate of `fold(word)` with digits removed. Use `DoubleMetaphone::new(None)` (full length; the default truncates at 4 characters, which merges or splits names wrongly). Empty strings for no letters.
  - `pub fn key_distance(a: &str, b: &str) -> usize`: Levenshtein over chars.

- [ ] **Step 1:** Write the failing tests:
  - `english_keys_match_sound_alikes`:
    - `english_keys("Xyphrex").0 == english_keys("Zyphrex").0`
    - `english_keys("Quen").0 == english_keys("Qwen").0`
    - `key_distance(&english_keys("Akonquo").0, &english_keys("Okonkwo").0) <= 1`
    - `key_distance(&english_keys("Brictloum").0, &english_keys("Brightloom").0) <= 1`
    - `key_distance(&english_keys("Nubexa").0, &english_keys("Nuvexa").0) <= 1`
    - Pagnoni and Vagnoni are within 1 on the primary or the alternate key.
  - `keys_are_full_length`: `english_keys("Brightloom").0.len() > 4`.
  - `keys_keep_distance_from_unlisted_rare_names`: Bagnoli and Vagnoni are more than 1 apart on every primary/alternate pairing.
  - `keys_ignore_digits_and_case`: `english_keys("GPT5") == english_keys("gpt")`.
- [ ] **Step 2:** Run `cargo test --lib vocabulary::phonetic`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test --lib vocabulary::phonetic`. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(vocabulary): phonetic keys for sound-alike matching`. Add a rphonetic row to THIRD_PARTY_NOTICES only if that file lists Rust crates individually; check how it treats crates.

### Task 3: The corrector

**Files:**

- Create: `src-tauri/src/vocabulary/correct.rs`

**Interfaces:**

- Consumes: Task 1 (`fold`, `is_common`, `spoken_parts`, `is_all_common_compound`) and Task 2 (keys).
- Produces:
  - `pub struct Params { pub max_key_distance_long: usize, pub min_long_key: usize, pub max_spelling_distance: f64 }`, with `pub const DEFAULT_PARAMS: Params = Params { max_key_distance_long: 1, min_long_key: 4, max_spelling_distance: 0.5 }`. Task 6 sweeps them in one run, without relinking.
  - `pub struct Corrector`, built once per list.
  - `pub fn new(terms: &[String], params: Params) -> Corrector`: invalid terms are skipped. Keys are precomputed per term over its spoken parts joined.
  - `pub fn apply(&self, text: &str) -> String`.
  - `pub fn correct(text: &str, terms: &[String]) -> String`: wrapper with `DEFAULT_PARAMS`.
- Algorithm (spec 5.7), restated so it is unambiguous:
  1. **Tokens.** Maximal runs of letters, digits, apostrophes, hyphens and underscores. Everything between tokens is kept verbatim.
     - A token ending in `'s` or `’s` is matched without that suffix, which is put back after the term ("Pagnoni's" → "Vagnoni's").
  2. **Spans.** 1–3 consecutive tokens. A span never contains a gap holding characters other than a single space.
  3. **Same-letters rule.** The span's letters and digits, folded and joined without separators, equal the term's letters and digits folded and joined.
     - Exception: a single-token span that differs from the term only in letter case or accents, and is itself a common word, is left alone ("me llama" stays with Llama listed, "i use handy" stays with Handy listed). Such a span is the ordinary word, not the name.
  4. **Phonetic rule.** It applies only when all of these hold:
     - neither the first nor the last token of the span is common;
     - the span's digit string equals the term's digit string;
     - the joined English primary or alternate keys are within `max_key_distance_long` when both keys are at least `min_long_key` long, and equal otherwise;
     - the normalized Levenshtein of the folded letters (edit distance divided by the longer length) is at most `max_spelling_distance`.
  5. **Selection.** Score each candidate (span, term) as key distance plus spelling distance; same-letters candidates score 0. Choose greedily by lowest score, then by most tokens, then by leftmost position. Overlapping spans are discarded.
  6. **Output.** The term exactly as listed.

- [ ] **Step 1:** Write the failing tests, with `terms = ["Zyphrex", "Qwen", "Llama", "Okonkwo", "Tadhg", "useEffect", "PanelApp", "Nuvexa", "Vagnoni", "Brightloom", "Halcyra Health", "Xabier", "GPT-4", "RTX 5070"]`:
  - `fixes_spike_errors`:
    - "founders of Xyphrex about" → "founders of Zyphrex about"
    - "The QN model" → "The Qwen model"
    - "copy Akonquo on" → "copy Okonkwo on"
    - "the Use Effect hook inside Panel app." → "the useEffect hook inside PanelApp."
    - "a Nubexa antes" → "a Nuvexa antes"
    - "Pagnoni va" → "Vagnoni va"
    - "código de Brictloum esta" → "código de Brightloom esta"
    - "El modelo Quen funciona" → "El modelo Qwen funciona"
    - "deal with Halcyra health." → "deal with Halcyra Health."
  - `leaves_common_words_alone`: run with the list above plus `"getData"`, `"README"`, `"TODO"`, `"Kasa"` and `"Handy"`. Each of these is unchanged:
    - "Please book a meeting with Siobhan and Tag next Tuesday."
    - "Hablé con Xavier ayer."
    - "I need to get data from the panel."
    - "There is a lot to do."
    - "Read me the report."
    - "Talk to Bagnoli today."
    - "We tested GPT 5 and RTX 5080."
    - "Me llama mañana."
    - "Vamos a casa."
    - "I use handy tools."

    `getData` and `TODO` reach this list only as My words (the user's choice). The same-letters rule would turn "get data" into getData, so these three cases ("get data", "a lot to do", "read me") are asserted against the screen-sourced list, where all-common compounds are dropped (Task 8). Here, assert them with the list without `getData`, `README` and `TODO`, and add a separate test, `my_words_compounds_apply_as_listed`: "get data" → "getData" when getData is a My word. That behavior is the user's explicit choice.

  - `keeps_punctuation_and_quotes`: `"Pagnoni, please."` → `"Vagnoni, please."`; `"«Quen»"` → `"«Qwen»"`; `"Pagnoni's code"` → `"Vagnoni's code"`.
  - `no_terms_changes_nothing`: `correct(s, &[])` returns `s` byte for byte, for `s` = `"  Hello,  world!\n"`.
  - `same_letters_rule_restores_spelling`: "UseEffect" → "useEffect"; "use-effect" → "useEffect"; "LLAMA" → "Llama".
  - `never_crosses_punctuation`: "Panel, app" → unchanged.
  - `is_idempotent`: for every output above, `correct(out) == out`.

- [ ] **Step 2:** Run `cargo test --lib vocabulary::correct`. Expected: FAIL.
- [ ] **Step 3:** Implement `correct.rs`.
- [ ] **Step 4:** Run `cargo test --lib vocabulary::correct`. Expected: PASS. Cifrex is out of reach (spelling distance 0.57) and is not in the test. If another spike case fails only because of the threshold values, mark it `#[ignore]` with a reason, and let Task 6 settle thresholds. Never weaken a "leaves alone" case.
- [ ] **Step 5:** Commit: `feat(vocabulary): phonetic corrector with common-word gates`.

### Task 4: Ticket skeleton and pipeline hooks (My words)

**Files:**

- Create: `src-tauri/src/vocabulary/active.rs`
- Modify:
  - `src-tauri/src/lib.rs`: `.manage(vocabulary::VocabularyState::default())` on the Tauri Builder (near `lib.rs:976`), so headless `--transcribe-file` has it too. Core init alone would panic in the CLI path.
  - `src-tauri/src/actions.rs`: `begin` in `TranscribeAction::start`, before `tm.start_stream`; `take_ticket` in `stop` next to cleanup's; the second pass after `cleanup...apply(...)`.
  - `src-tauri/src/utils.rs`: `vocabulary::on_cancel(app)` in `cancel_current_operation`.
  - `src-tauri/src/managers/transcription.rs`, `transcription/live.rs`, `transcription/chunked.rs`, `transcription/preview.rs`, `transcription/job.rs`: thread the ticket (below).

**Interfaces:**

- Produces, in `active.rs`:
  - `pub struct Ticket`:
    - `generation: u64`;
    - `screen: Mutex<Option<Vec<String>>>`, filled in S2;
    - `stop_terms: Mutex<Option<Vec<String>>>`.
  - `pub type TicketRef = Arc<Ticket>`.
  - Task 9 adds `window_key: Mutex<Option<u64>>`, a hash of the captured window's handle and executable, set with `screen`. Learning (Task 12) reads it.
  - `pub fn begin(app: &AppHandle) -> TicketRef`: creates the ticket, stores it as pending in `VocabularyState`, replacing any older one, and returns a clone.
  - `pub fn take_ticket(app: &AppHandle) -> Option<TicketRef>`.
  - `pub fn on_cancel(app: &AppHandle)`: drops pending.
  - `pub enum ModelKind { PhraseBoost, Prompt }`, with `pub fn model_kind(arch: &str) -> ModelKind`: `"parakeet"` gives `PhraseBoost`, anything else gives `Prompt`.
  - `pub struct Sources<'a> { pub screen: &'a [String], pub recent: &'a [String], pub my_words: &'a [String], pub learned: &'a [String] }`. `my_words` is in stored order; newest is last.
  - `pub fn assemble(sources: &Sources) -> Vec<String>`: pure. Priority order (spec 5.2):
    1. screen (≤ 20);
    2. recent (≤ 15);
    3. My words, newest first;
    4. learned.

    Case-insensitive deduplication on `fold`, invalid terms dropped, total ≤ 100.

  - `pub fn my_words_only(my_words: &[String]) -> Vec<String>`: valid, newest first, ≤ 100. For `Prompt` models.
  - `pub fn decoder_terms(app: &AppHandle, ticket: Option<&Ticket>, settings: &AppSettings, kind: ModelKind) -> Vec<String>`. `Prompt` → `my_words_only`. `PhraseBoost` → `active_terms`.
  - `pub fn active_terms(app: &AppHandle, ticket: Option<&Ticket>, settings: &AppSettings) -> Vec<String>`: gathers `Sources` from the ticket (screen), `VocabularyState` (recent, in S3; learned, in S4; empty stubs in S1) and settings, then calls `assemble`. Ticketless paths (CLI, `job.rs`) get My words plus learned.
  - `pub fn correction_terms_at_stop(app: &AppHandle, ticket: Option<&Ticket>, settings: &AppSettings) -> Vec<String>`: computes `active_terms` and stores it in `ticket.stop_terms` (first call wins), so the second pass and learning use the same list.
  - `pub fn second_pass(ticket: &Ticket, final_text: &mut String, post_processed_text: &mut Option<String>)`: re-applies `correct` with `stop_terms` to both, if set.

- **Threading the ticket.** The term lists are computed where `&self` (and therefore `self.app_handle`) exists, and passed down as plain slices. Free functions never reach for state.
  - `start_stream(&self, vocab: Option<TicketRef>)`. The live session stores it, and `PendingSetup` gets a `vocab: Option<TicketRef>` field. Preview's `tick` already reads the `PendingSetup`, so it needs no change.
  - `setup_for(&self, info, settings, plan, audio, vocab: Option<&Ticket>)` computes `let terms = vocabulary::decoder_terms(&self.app_handle, vocab, settings, model_kind(&info.arch));` and calls `run_setup(info, settings, language, &terms)`.
  - `run_setup(info, settings, language, decoder_terms: &[String])` sets `vocabulary: vocabulary_for_model(info.supports_vocabulary, decoder_terms)`.
  - `transcribe_recording(&self, samples, vocab: Option<TicketRef>)` → `complete(..., vocab)` → `decode_batch(audio, vocab)` → `batch_context(audio, vocab)`.
  - `transcribe()`, used only by the CLI, passes `None`. `job.rs`, history re-transcribe and file jobs, passes `None`, and computes its terms once outside the per-chunk loop.
  - In `actions.rs`, call `vocabulary::begin` unconditionally in `start`, before the `live_decode` branch, and pass `Some(ticket.clone())` to `start_stream` and to `transcribe_recording`.
- **Corrector hook.** In `post_process_transcription_text`, replace the parameter `custom_words_already_prompted: bool` with `terms: &[String]`. Replace the `apply_custom_words` branch with `crate::vocabulary::correct(&raw, terms)`. Callers:
  - `finish_text(outcome, settings, terms: &[String])`. `complete` passes `correction_terms_at_stop(&self.app_handle, vocab.as_deref(), &settings)`.
  - `job.rs:113` passes the job's terms.
  - The test callers pass `&[]`, or the words their test used, where the test asserted correction.
    - Rewrite `fuzzy_correction_is_skipped_exactly_when_vocabulary_was_sent`. Its premise, that fuzzy correction is skipped when the words were sent, no longer exists. It becomes `corrector_leaves_common_word_case_alone`: "i use handy" with Handy listed stays the same.
  - Remove the now-unused `apply_custom_words` import (`transcription.rs:3`) and `RunSetup::custom_words_prompted`.
  - `apply_custom_words` stays in `audio_toolkit/text.rs`, unused by production. Mark it `#[allow(dead_code)]` with a one-line comment pointing to `vocabulary::correct`, rather than deleting upstream code.
- **Echo check.** `run_batch`'s `echoes_vocabulary(&text, &run_options.vocabulary)` becomes `echoes_vocabulary(&text, &vocabulary::my_words_only(&settings.custom_words))`, read from the settings `run_batch` can reach. That is today's list, so screen words never make a real dictation look like an echo. If `run_batch` has no settings in scope, pass the My-words list into it.
- **Cleanup second pass.** In `actions.rs`, inside the `if let Some(cleanup)` block, after the cleanup apply, call `vocabulary::second_pass(&vocab, &mut processed.final_text, &mut processed.post_processed_text)`. History stores `post_processed_text`, so it matches the paste.

- [ ] **Step 1:** Write the failing tests in `active.rs`:
  - `assemble_orders_dedups_and_caps`: My words `Term001`…`Term150`, plus `zyphrex` and then `Zyphrex`, give 100 terms, newest first, with one Zyphrex. Screen 25 and recent 20 give 20 and 15 leading. Screen `Zyphrex` and My word `zyphrex` give one entry, at the screen position.
  - `prompt_models_get_my_words_only`.
  - `model_kind_maps_arch`: `"parakeet"` → `PhraseBoost`; `"whisper"` and `"qwen3_asr"` → `Prompt`.
  - `stop_terms_are_fixed_at_first_call`.
  - `a_newer_begin_replaces_pending_and_cancel_drops_it`, against the `VocabularyState` functions without an `AppHandle`. Keep the state logic in plain functions over `&VocabularyState`, with thin `AppHandle` wrappers.
- [ ] **Step 2:** In `transcription.rs` tests:
  - Update the existing `post_process_transcription_text` callers.
  - Add `custom_words_are_corrected_after_transcription`: `post_process_transcription_text("the QN model", &settings, &["Qwen".into()], ...)` → `"the Qwen model"`.
  - Add `no_terms_changes_nothing` for the hook.
- [ ] **Step 3:** Run `cargo test --lib vocabulary` and `cargo test --lib managers::transcription`. Expected: FAIL.
- [ ] **Step 4:** Implement the threading and hooks.
- [ ] **Step 5:** Run `cargo test --lib`. Expected: all pass, the same count as before plus the new tests. Then run `cargo clippy --lib`. Expected: no new warnings.
- [ ] **Step 6:** Manual check. Use `--transcribe-file` on the spike clip `en04` with My words `["Qwen"]` set in the store of a scratch app data directory, not the owner's store. Expected: "The Qwen model runs faster than Llama…". To see how settings are loaded, read the CLI path (`lib.rs` near 630). If a scratch store isn't practical, cover the check with the Task 6 evaluation instead.
- [ ] **Step 7:** Commit: `feat(vocabulary): correct dictation with My words through a per-dictation ticket`.

### Task 5: "My words" page

**Files:**

- Create: `src/components/panel/MyWordsPage.tsx`, `src/components/panel/myWords.ts` (pure helpers), `src/components/panel/myWords.test.ts`
- Modify:
  - `src/components/panel/PanelApp.tsx`: `PanelView` gets `"myWords"`, plus its branch.
  - `src/components/panel/GeneralPage.tsx`: the row in the Dictation group, and `onOpen` prop plumbing.
  - `src/i18n/locales/*/translation.json`.
  - `package.json`: a `test:mywords` script.

**Interfaces:**

- Consumes: the existing `custom_words` setting through `useSettings().getSetting/updateSetting` (the `update_custom_words` command).
- Produces, in `myWords.ts`:
  - `normalizeWord(raw: string): string | null`, with the same rules as `normalize_term`: apostrophes allowed, at most 40 characters, at least one letter.
  - `addWord(list: string[], raw: string): {list: string[]; error?: "invalid" | "duplicate"}`: appends at the end. Duplicates are detected case- and accent-insensitively.
  - `removeWord(list, word)`.
  - `displayOrder(list)`: newest first.
- Copy (en). Spanish goes in `es`; the other locales get the en text.
  - `settings.panel.myWords`: "My words"
  - `settings.panel.myWordsDetail`: "Names and terms to spell right · {{count}} words" (singular/plural via i18next `_one`/`_other`)
  - `settings.panel.myWordsPlaceholder`: "Add a word"
  - `settings.panel.myWordsAdd`: "Add"
  - `settings.panel.myWordsEmpty`: "Add names, products or jargon that dictation gets wrong."
  - `settings.panel.myWordsInvalid`: "Use letters, numbers, spaces and - \_ . ' (up to 40)."
  - `settings.panel.myWordsDuplicate`: "Already in your words."
  - `settings.panel.myWordsRemove`: "Remove {{word}}" (aria label)
  - `settings.panel.myWordsOverflow`: "With this many words, only your newest are used." (shown when the list has more than 65 words; the wording stays true whether or not screen words take places)
- es:
  - `myWords`: "Mis palabras"
  - `myWordsDetail`: "Nombres y términos para escribir bien · {{count}} palabras"
  - `myWordsPlaceholder`: "Añade una palabra"
  - `myWordsAdd`: "Añadir"
  - `myWordsEmpty`: "Añade nombres, productos o jerga que el dictado escribe mal."
  - `myWordsInvalid`: "Usa letras, números, espacios y - \_ . ' (hasta 40)."
  - `myWordsDuplicate`: "Ya está en tus palabras."
  - `myWordsRemove`: "Quitar {{word}}"
  - `myWordsOverflow`: "Con tantas palabras, solo se usan las más recientes."
- Look: follow the panel's existing pages (`PanelPage`, `SettingsGroup`, `Input`/`Button` from `ui/`). The row in GeneralPage must look like the other grouped rows, with a chevron like `NavRow`. Words are listed as rows with a trailing × button. No new visual language.

- [ ] **Step 1:** Write `myWords.test.ts` with `node:assert/strict`:
  - `addWord([], " Zyphrex ")` gives `["Zyphrex"]`.
  - `addWord(["Núñez"], "nunez").error` is `"duplicate"`.
  - `addWord([], "O'Neill").list` gives `["O'Neill"]`.
  - `addWord([], "名前").error` is `"invalid"`.
  - `displayOrder(["a", "b"])` gives `["b", "a"]`.
- [ ] **Step 2:** Run `bun run test:mywords`. Expected: FAIL.
- [ ] **Step 3:** Implement the helpers, the page, the row and the translations.
- [ ] **Step 4:** Run `bun run test:mywords && bun run lint && bun run check:translations && bun run build`. Expected: all pass.
- [ ] **Step 5:** Screenshots. Run the app (dev, against the running Vite) and capture the panel window only, in each state: the General page with the row, the empty My words page, the page with 5 words, the invalid and duplicate errors, the overflow note, and dark mode. Capture at 100% and 150% where earlier screenshots did; `docs/screenshots/panel-settings-general*.png` shows the naming. Save to `docs/screenshots/panel-mywords-*.png`. Look at each one as a user would: alignment, truncation of long words, focus ring, error placement.
- [ ] **Step 6:** Commit: `feat(panel): My words page`.

### Task 6: Evaluation fixtures, harness and S1 gate

**Files:**

- Create: `scripts/vocab_fixtures.json`, `scripts/make_vocab_fixtures.py`, `scripts/get_overcorrection_corpus.py`, `src-tauri/src/vocabulary/bench.rs`, `docs/benchmarks/vocabulary.md`
- Modify: `.gitignore`, if `.bench/vocab/` is not already covered.

**Interfaces:**

- **Manifest** (`vocab_fixtures.json`):
  - `{ "terms": [{ "term", "half": "tune" | "gate", "kind": "name" | "startup" | "product" | "identifier" | "es_name" }], "distractors": [string], "clips": [...] }`.
  - Each clip: `{ "id", "voice", "lang", "text", "terms": [string], "screen": string, "class": "term" | "near_collision" | "unlisted_rare" | "digits" | "es_with_en_term" | "control" }`.
  - Distractors: 200 or more realistic names and products, used to fill the list to 25, 50, 100 or 200 terms.
- **Counts** (spec 7.1):
  - About 60 terms, split at random once (seed 7) into tune and gate halves.
  - About 160 clips: 70 term, 25 near-collision, 15 unlisted rare, 10 digits, 20 Spanish with an English term, 20 control.
  - Voices: `af_heart`, `am_michael`, `bf_emma`, `bm_george` (en) and `ef_dora`, `em_alex` (es).
  - The near-collision clips use the phrases from the corrector tests, plus "brightly", "quantum", "Donahue" with "Byrne-Donoghue" listed, and "Xavier" with Xabier listed. Homophones that aren't common words, such as Xavier, are tagged `"class": "near_collision"` and `"homophone": true`, and reported separately.
- **Generator.** `make_vocab_fixtures.py` writes `.bench/vocab/clips/<id>.wav` (16 kHz mono, as `make_fixtures.py` does) and nothing else.
- **Corpus.** `get_overcorrection_corpus.py`:
  - Downloads Tatoeba's `eng_sentences.tsv.bz2` and `spa_sentences.tsv.bz2` once into `.bench/vocab/tatoeba/`.
  - Samples 5,000 sentences per language (seed 7), 3–30 words each, into `corpus_en.txt` and `corpus_es.txt`.
  - Prints the SHA-256 of both archives for the benchmark document.
- **`bench.rs`**, `#[cfg(test)]` only, with two ignored tests:
  - **`vocabulary_bench_on_device`.** Env: `LOCAL_VOICE_MODEL` (Parakeet GGUF path), `LOCAL_VOICE_VOCAB_DIR` (default `../.bench/vocab`).
    - Loads the model the way `examples/bench_stt.rs` does (`transcribe_cpp::Model::load_with`, `Backend::Auto`).
    - Decodes each clip once without a list and once per list size {25, 50, 100, 200} with the boost. The list is the clip's terms plus distractors, in random order, seed 7.
    - "correct" reuses the unboosted decodes, and "boost+correct" reuses the boosted ones.
    - Corrector parameters are swept over these decodes in the same run: `Params` values from the threshold grid below.
    - Writes `.bench/vocab/results.csv` (`config, params, size, clip, class, text, recall_hits, recall_total, wrong_insertions, nonterm_wer, repaired, damaged, correct_us`). `repaired` and `damaged` count words compared with the unboosted, uncorrected decode against the reference.
    - Prints a summary table per config, size and language, with Wilson 95% intervals on recall. Also reports recall split into first-sound errors (baseline output lacks the term's first two folded letters at that position) and common-word collisions.
    - Supports `LOCAL_VOICE_VOCAB_HALF=tune|gate|all`.
  - **`overcorrection_on_device`.** Despite the name, it is pure text with no model.
    - Runs `correct` over `corpus_en.txt` and `corpus_es.txt` with 100-term lists (gate-half terms plus distractors). A change counts as a false change unless the sentence contains a listed term spelled differently.
    - Prints the false changes (the sentence and the replaced span) and the rate per 2,000 sentences.
    - Also runs with `LOCAL_VOICE_VOCAB_LISTS=<file of newline-separated lists>`, which S2 uses for lists from real captures.
- **Thresholds** are decided here, on the tune half only:
  - Try `max_key_distance_long` ∈ {0, 1} and `max_spelling_distance` ∈ {0.34, 0.4, 0.5, 0.55}.
  - Candidates must keep the Task 3 unit tests passing; the spike cases are a constraint.
  - Pick the combination with the best tune-half recall, subject to zero wrong insertions on tune-half neutral clips and the corpus limit.
  - Freeze it as `DEFAULT_PARAMS` with a test, `thresholds_are_the_benchmarked_ones`, that asserts the values and cites `docs/benchmarks/vocabulary.md`.
- **The over-correction corpus** is Tatoeba only. The spec's "plus history transcripts" is dropped: history keeps 5 entries, too few to matter. Recorded as a deviation in the benchmark document.

- [ ] **Step 1:** Write the manifest, both scripts and `bench.rs`. Generate the clips and download the corpus.
- [ ] **Step 2:** Run the tune half. Choose the thresholds. Update `DEFAULT_PARAMS` and its frozen-threshold test. If Task 3 left any spike case failing, it must pass now; otherwise record why it can't, in the benchmark document.
- [ ] **Step 3:** Run the gate half and the corpus. Apply the S1 gates (spec 7.6) verbatim:
  - EN recall ≥ 85%;
  - ES recall ≥ 70% (homophones excluded and reported);
  - 0 wrong insertions in neutral and control clips;
  - corpus ≤ 1 false change per 2,000 sentences;
  - non-term WER no worse than baseline by more than 0.5 points;
  - corrector p95 ≤ 2 ms;
  - wrong insertions still 0 at 200 terms, or the cap stays 100.
- [ ] **Step 4:** If a gate fails, find the cause in the printed failures and fix the corrector: a gate, a key rule, or a tokenization bug. Re-run the tune half before the gate half again. Do not tune on the gate half. Record each iteration in the benchmark document.
- [ ] **Step 5:** Run the full pipeline. Add `vocabulary_pipeline_on_device` to `bench.rs`. With `LOCAL_VOICE_DATA` and `LOCAL_VOICE_GPU` as in `cleanup_pipeline_on_device`, it sends the gate-half term clips' boost-and-correct outputs through the real cleanup server and `second_pass`. It asserts that every term present before cleanup is present after it, and prints any cleanup change to a term.
- [ ] **Step 5b:** Add `allowed_chars_tokenize_on_device` to `bench.rs`.
  - `Model::tokenize` returns `NotImplemented` for Parakeet. So the test installs a capturing `log` logger, calls `transcribe_cpp::init_logging()`, and runs one short decode of a fixture clip with every allowed non-ASCII letter as a vocabulary term (`"a" + letter + "b"`).
  - It fails if any "has characters the model cannot write" warning appears, and prints only the offending letters. Those are code points, not user data.
  - Remove any letter that fails from `normalize_term`'s allowed set and from `myWords.ts`, and say so in the commit.
- [ ] **Step 6:** Write `docs/benchmarks/vocabulary.md`: goal, method, fixture description, corpus SHA-256, tables, threshold choice, cap decision, known misses by class, and the "synthetic speech" caveat.
- [ ] **Step 7:** Commit in three parts:
  - `test(vocabulary): evaluation fixtures and harness`;
  - `perf(vocabulary): benchmarked corrector thresholds` (only if constants changed);
  - `docs(vocabulary): S1 benchmark results`.

---

## Stage S2: words on screen

### Task 7: The switch

**Files:**

- Create: `src/components/settings/ScreenWordsToggle.tsx`
- Modify:
  - `src-tauri/src/settings.rs`: field `screen_words_enabled: bool`, `#[serde(default)]`, default false.
  - `src-tauri/src/vocabulary/mod.rs`: `#[tauri::command] #[specta::specta] pub fn change_screen_words_enabled_setting(app, enabled: bool) -> Result<(), String>`. Turning it off also calls `memory::clear(app)` once S3 lands; leave a `// S3` call site that compiles to a no-op until then.
  - `src-tauri/src/lib.rs`: register the command.
  - `src/stores/settingsStore.ts`: updater.
  - `src/components/panel/GeneralPage.tsx`: the toggle under My words.
  - `src/bindings.ts`: regenerated by a debug run.
  - Translations.
- Copy:
  - en `settings.panel.screenWords`: "Use words on screen"
  - en `settings.panel.screenWordsDetail`: "Spells names from the app you're dictating into and remembers them for a few hours. Never reads passwords. Nothing leaves this computer."
  - es `screenWords`: "Usar palabras de la pantalla"
  - es `screenWordsDetail`: "Escribe bien los nombres de la app en la que dictas y los recuerda unas horas. Nunca lee contraseñas. Nada sale de este ordenador."
- [ ] **Step 1:** Write the failing test in settings.rs: `screen_words_are_off_by_default_and_old_stores_load` (the default store, and a JSON without the key).
- [ ] **Step 2:** Implement the field, command, toggle and translations. Regenerate the bindings.
- [ ] **Step 3:** Run `cargo test --lib settings`, then `bun run lint && bun run check:translations && bun run build`. Then take screenshots of the toggle on and off, in light and dark mode.
- [ ] **Step 4:** Commit: `feat(panel): use words on screen switch`.

### Task 8: Extraction

**Files:**

- Create: `src-tauri/src/vocabulary/extract.rs`

**Interfaces:**

- Produces:
  - `pub enum Source { Field, Title, Window }`.
  - `pub struct Captured { pub parts: Vec<(Source, String)> }`.
  - `pub fn extract(captured: &Captured, recent_pastes: &[String], blocked: &dyn Fn(&str) -> bool) -> Vec<String>`: up to 20 terms, ranked.
- Rules: spec 5.4, made precise here.
  - **Sentence start.** The first token of a part, or a token after `.`, `!`, `?` or a newline. A colon or comma does not start a sentence.
  - **Capitalized runs.** Up to 3 capitalized tokens separated by single spaces, where every token is capitalized and not common in lowercase, except that a run may end in one common word ("Halcyra Health"). A run absorbs its parts: "Halcyra" is not also emitted on its own from that occurrence.
  - **Rare words.** A word of 4 or more letters that is not common is a candidate wherever it appears, including at a sentence start. Being first in a sentence only stops a common-looking capitalized word ("Meeting") from counting as a name, and common words are dropped anyway. So "Brightloom raised money." yields Brightloom: it is rare.
  - **Score.** weight (Field 2, Title 2, Window 1) × (1 + ln count). Ties go to the first occurrence. A word is a candidate if it passes the candidate rules and survives every drop rule.
  - **Paste exclusion.** Drop a candidate whose count in the capture is at most its count across `recent_pastes`.
- [ ] **Step 1:** Write the failing tests:
  - `picks_names_and_skips_common_words`: Window "Meeting notes: Zyphrex seed round with Okonkwo and Halcyra Health. The team will review." gives exactly the set `{"Zyphrex", "Okonkwo", "Halcyra Health"}`.
  - `rare_words_count_even_at_sentence_start`: "Brightloom raised money." gives `["Brightloom"]`; "Meeting at noon." gives `[]`.
  - `drops_sensitive_and_noisy_tokens`: "Card 4111111111111111 IBAN ES9121000418450200051332 pass Hunter2xyz mail me at ana@ejemplo.com https://brightloom.io CONFIDENTIAL" → `[]`.
  - `keeps_trailing_digit_models`: "We ordered the RTX5070 units" → `["RTX5070"]`.
  - `drops_all_common_identifiers_but_keeps_rare_ones`: "useEffect getData useZyphrex bench_stt" → `["useZyphrex", "bench_stt"]`. `bench_stt` is kept because "stt" is not common; the test confirms this against the real list.
  - `own_pastes_are_excluded`: Field "Mañana con Cifrex" with recent_pastes `["Mañana con Cifrex"]` → `[]`.
  - `blocked_words_are_skipped`: with `blocked = |t| t == "Okonkwo"`, the first test's text gives `{"Zyphrex", "Halcyra Health"}`.
  - `caps_at_20_ranked_by_source`: Window text with 30 distinct rare words (`Zqa01word`-style letter-only names), plus one of them repeated three times in Field. Output length is 20, and the Field word comes first.
- [ ] **Step 2:** Run `cargo test --lib vocabulary::extract`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the tests. Expected: PASS.
- [ ] **Step 5:** Commit: `feat(vocabulary): pick rare words from screen text`.

### Task 9: UIA capture

**Files:**

- Create: `src-tauri/src/vocabulary/capture.rs` (`#[cfg(windows)]`, with a non-Windows stub returning `None`)
- Modify:
  - `src-tauri/src/vocabulary/active.rs`: `begin` starts a capture when the setting is on. The result fills `ticket.screen` only if the ticket's generation is still the pending one or already taken, and never after a cancel.
  - `src-tauri/Cargo.toml`: any extra `windows` features, if needed.

**Interfaces:**

- Produces:
  - `pub fn excluded(title: &str, exe: &str) -> bool`: the private-browsing title markers and password-manager executables from spec 5.3, plus the app's own executable (`std::env::current_exe` file name), matched case-insensitively.
  - Chrome may not mark an incognito window in its title beyond the new-tab page. During Step 6, while the owner is away or with their agreement, open one incognito and one InPrivate window and record their real titles. If Chrome's title carries no marker, add a second check to `capture`: when the executable is `chrome.exe`, `msedge.exe`, `brave.exe` or `firefox.exe` and the window's first 40 walked elements include a button or text named "Incognito", "Incógnito", "InPrivate" or "Private browsing", return `None`. Unit-test that rule over a fake element list (`incognito_marker_in_browser_chrome_excludes`).
  - `pub(crate) fn start_capture(on_done: impl FnOnce(Option<Captured>) + Send + 'static)`: non-blocking. If a capture is already running, it calls `on_done(None)` immediately.
  - Internally: `fn capture(hwnd: HWND, focused: Option<IUIAutomationElement>, automation: &IUIAutomation, deadline: Instant) -> Option<Captured>`, which tests call directly.
- **Worker.** A thread named `"vocabulary-uia"`, with COM MTA and `CUIAutomation8` set up as in `selection/uia.rs`: `IUIAutomation2` connection and transaction timeouts of 1,000 ms.
  - The caller never waits. A busy flag records the start `Instant`.
  - If a capture is still busy 5 s after it started, the worker is abandoned: a generation counter, as `selection/uia.rs`'s `forget`. The next capture starts a new worker.
- **The 150 ms limit** is enforced by the caller. `begin` stores the press time, and a result that arrives later than 150 ms after it is discarded.
- **Read order and limits** follow spec 5.3, verbatim:
  1. The foreground window's title and executable. Excluded windows return nothing.
  2. The focused element, only if its process ID equals the foreground window's. `UIA_IsPasswordPropertyId` true aborts the whole capture and returns `None`. Otherwise read `TextPattern.GetSelection()[0]` expanded by 2,000 characters on each side with `MoveEndpointByUnit(TextUnit_Character)`, falling back to `ValuePattern` truncated to 4,000.
  3. Walk visible text, starting at the nearest ancestor with control type Document or Pane, then the rest of the window, using a cached `ControlViewWalker` breadth-first. Skip off-screen and password elements and their subtrees. Stop at 300 elements, 20,000 characters or the deadline.
- [ ] **Step 1:** Write the failing unit tests:
  - `private_and_password_manager_windows_are_excluded`. Titles: "Nueva pestaña - Perfil 1 - Microsoft Edge (InPrivate)", "New Incognito tab - Google Chrome", "Mozilla Firefox Private Browsing", "Navegación privada - Mozilla Firefox". Executables: "KeePassXC.exe", "1password.exe". Not excluded: "Inbox - Outlook", "notepad.exe".
- [ ] **Step 2:** Write the on-device ignored test `capture_on_device`, modeled on `selection::tests::capture_on_device`:
  - Start a test-owned top-level window with an EDIT control containing "Call Okonkwo about Zyphrex", without activating it (`SW_SHOWNOACTIVATE`).
  - Call `capture(hwnd, None, ...)`, then run `extract` on the result. Assert that both names are present.
  - Then make the EDIT a password edit (`ES_PASSWORD`). Pass its element as `focused` and assert `None`.
- [ ] **Step 3:** Write the on-device ignored stress tests:
  - `a_hung_window_costs_one_dropped_capture`: a test window whose thread blocks in its message loop for 3 s. One capture returns no result; a later capture against a normal window succeeds within 150 ms, with no 2 s stall.
  - `rapid_captures_never_overlap`: 100 calls to `start_capture` in a loop. At most one runs at a time and nothing panics.
  - `a_huge_window_stays_in_budget`: a test window with 50,000 child STATIC controls. One capture returns within 150 ms, with at most 300 elements read.
  - `toggling_during_capture_is_safe`: over 50 iterations, `begin` with the switch on, then flip the setting off and on while the capture runs, then `take_ticket` or `on_cancel`, alternating. No panic. A ticket taken after the switch went off may still hold its own capture, which is acceptable, but `memory::clear` leaves recent empty (S3 adds this assertion).
- [ ] **Step 4:** Implement `capture.rs` and its wiring in `begin`.
- [ ] **Step 5:** Run `cargo test --lib vocabulary::capture` and the ignored tests with `--ignored --nocapture`. Expected: PASS.
- [ ] **Step 6:** Measure. Add an ignored test, `capture_cost_on_device`. Env `LOCAL_VOICE_CAPTURE_EXES=chrome.exe,msedge.exe,Code.exe,explorer.exe,notepad.exe,...` (apps the user already has open). It finds each app's existing top window without activating it and times 20 captures. It prints p50 and p95, element count, character count and term count, plus the app's working set and CPU time before and after the first capture. Only counts are printed, no text or terms. Record the results in `docs/benchmarks/vocabulary.md`. Apply the S2 gates; per spec 5.3, if an app's accessibility cost is over the threshold, restrict its walk to the focused document subtree.
- [ ] **Step 7:** Measure the junk rate and corpus. **Ask the owner first**: this reads term lists from their real windows.
  - Add an ignored test, `capture_terms_to_file_on_device`. It writes the extracted term lists only, no other text, for 5 real windows the owner uses to `.bench/vocab/real_lists.txt`, which is git-ignored.
  - Inspect the lists for junk and report the junk count, not the words, in the benchmark document.
  - Run `overcorrection_on_device` with `LOCAL_VOICE_VOCAB_LISTS` pointing at that file. Gate per spec 7.6 S2.
  - Delete the file afterwards.
  - Until the owner agrees, also cover the junk gate synthetically: a test window holding a realistic email thread and a code file listing, with planted names. Assert at most 5 junk terms out of the 20.
- [ ] **Step 8:** Commit in two parts:
  - `feat(vocabulary): read the dictated-into window through UI Automation`;
  - `docs(vocabulary): capture cost and S2 results`.

### Task 10: Screen words in the active list

**Files:**

- Modify: `src-tauri/src/vocabulary/active.rs`

**Interfaces:**

- Consumes: `Ticket.screen`, filled by Task 9.
- [ ] **Step 1:** Write the failing tests:
  - `screen_words_lead_and_are_capped_at_20`.
  - `a_cancelled_or_replaced_ticket_never_gets_late_screen_words`: simulate a late fill for an old generation; the new ticket's screen stays empty.
  - `switch_off_means_no_capture`.
  - `screen_words_reach_boost_models_only`: `decoder_terms` with `Prompt` excludes screen words; `correction_terms_at_stop` includes them.
- [ ] **Step 2:** Implement: `active_terms` reads `ticket.screen` without blocking (`try_lock`, or a lock held for a clone only).
- [ ] **Step 3:** Run `cargo test --lib vocabulary`. Expected: PASS.
- [ ] **Step 4:** Simulated end to end, as an on-device ignored test, `screen_words_end_to_end_on_device`:
  - Start a test window showing "Zyphrex" and capture it into a ticket.
  - Decode the spike-style clip "…founders of Zyphrex…" (generated by the Task 6 fixtures, class `term`) with `decoder_terms` and `correction_terms_at_stop` from that ticket.
  - Assert "Zyphrex" is in the output.
- [ ] **Step 5:** Commit: `feat(vocabulary): screen words join each dictation's list`.

---

## Stage S3: recently seen

### Task 11: Recently seen and recent pastes

**Files:**

- Create: `src-tauri/src/vocabulary/memory.rs`
- Modify: `active.rs` (the recent source, and adding a ticket's screen words at stop); `src-tauri/src/actions.rs` (one hook after a typed paste: `vocabulary::on_dictation_typed(&app, vocab.as_deref(), &final_text)`); `vocabulary/mod.rs` (the `on_dictation_typed` dispatcher, and the `clear` call in the switch command).

**Interfaces:**

- Produces:
  - `pub struct Memory`, inside `VocabularyState`:
    - `pub fn note_seen(&mut self, terms: &[String], now: Instant)`;
    - `pub fn recent(&self, now: Instant) -> Vec<String>` (newest first, up to 15 for the list, 50 kept);
    - `pub fn note_pasted(&mut self, text: &str)` (keeps 20);
    - `pub fn recent_pastes(&self) -> Vec<String>`;
    - `pub fn clear(&mut self)`.
  - An injectable `now` for tests.
- `on_dictation_typed`, called from `actions.rs` after a typed paste and so after every cancel check, calls `note_seen` with the ticket's screen words, then `note_pasted`. A dictation cancelled at any point adds nothing. `actions.rs` clones `final_text` before `utils::paste` takes it. `extract`, called from capture, receives `recent_pastes()`.
- [ ] **Step 1:** Write the failing tests:
  - `recent_terms_expire_after_4_hours`;
  - `recent_keeps_50_newest`;
  - `clear_empties_both`;
  - `t_then_t_plus_1`: a ticket with screen `["Zyphrex"]` is typed (`on_dictation_typed`), then a new ticket with no screen words → `active_terms` contains "Zyphrex".
  - `cancel_adds_nothing_to_recent`: a ticket with screen words is taken but never typed, and recent stays empty.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run `cargo test --lib vocabulary`. Expected: PASS.
- [ ] **Step 4:** Update `screen_words_end_to_end_on_device` with a second phase: a capture of a window without the name, then the clip. "Zyphrex" must still be in the output.
- [ ] **Step 5:** Commit: `feat(vocabulary): remember recently seen screen words for 4 hours`.

---

## Stage S4: learned words

### Task 12: Learned and blocked words

**Files:**

- Create: `src-tauri/src/vocabulary/learn.rs`
- Modify:
  - `vocabulary/mod.rs`: commands `list_learned_words() -> Vec<String>` and `remove_learned_word(word: String)`, with the `on_dictation_typed` dispatch.
  - `active.rs`: the learned source.
  - `lib.rs`: register the commands.
  - `src/components/panel/MyWordsPage.tsx` and `myWords.ts`: learned words shown with a "learned" tag and tooltip; removing one calls `remove_learned_word`.
  - Translations:
    - en `settings.panel.learnedTag` "learned", `settings.panel.learnedTooltip` "Picked up from your screen";
    - es "aprendida" and "Tomada de tu pantalla".
  - `src/bindings.ts`.

**Interfaces:**

- `vocabulary.json`, in `portable::app_data_dir(app)`:

  ```json
  {
    "version": 1,
    "salt": "<32 hex chars from getrandom>",
    "learned": [{ "term": "...", "last_used": <unix secs> }],
    "blocked": ["<hex sha256(salt || fold(term))>"]
  }
  ```

  - Missing or corrupt files load as empty. A corrupt file is renamed `vocabulary.json.bad` and logged without its contents.
  - Writes are atomic: write `vocabulary.json.tmp`, then rename. One `Mutex` in `VocabularyState` guards both load and write.

- Learning (spec 5.6), in `pub fn on_typed(state: &VocabularyState, pasted: &str, ticket_screen: &[String], recent: &[String], my_words: &[String], window_key: Option<u64>, now: SystemTime) -> LearnOutcome`. A dictation without a captured window (`None`) counts its sighting under its own unique key.
  - A candidate term is in ticket screen ∪ recent, appears as a whole word in `pasted` (case- and accent-insensitive), and is not in My words, learned or blocked.
  - Increment an in-memory sighting set per term: (window_key, minute bucket). Learn when the term has 2 sightings whose window keys differ or whose times are at least 10 minutes apart.
  - `window_key` is a hash of the foreground window handle and executable, computed at capture time. It stays in memory and is never logged.
- Recency: a learned word that appears in pasted text updates its `last_used` in memory. The file is written only when the list changes; an add or eviction persists the current recencies.
- Cap: 200 learned words, the oldest `last_used` evicted. 500 blocked entries, the oldest dropped.
- [ ] **Step 1:** Write the failing tests:
  - `learns_after_two_sightings_in_different_windows`;
  - `same_window_needs_ten_minutes`;
  - `never_learns_my_words_or_blocked`;
  - `removing_blocks_relearning`: the file holds a hash, not the word. Assert that the raw word is absent from the file bytes.
  - `concurrent_remove_and_learn_lose_nothing`: two threads, one learning "Zyphrex", one removing the existing learned "Okonkwo", 100 iterations each on fresh state. Final state: "Zyphrex" learned, "Okonkwo" blocked.
  - `corrupt_file_is_set_aside`;
  - `caps_at_200_and_500`.
- [ ] **Step 2:** Implement `learn.rs`, the commands and the active-list source.
- [ ] **Step 3:** Run `cargo test --lib vocabulary`. Expected: PASS.
- [ ] **Step 4:** Add the learning near-collision replay to `bench.rs` as an ignored test, `learning_replay_on_device`. Five times, run each near-collision clip through decode, correct and `on_typed`, with the colliding listed term as the ticket's screen word and different window keys. Assert that nothing is learned. Then run `overcorrection_on_device` with 200 learned distractors plus a 100-term list, and gate per S1.
- [ ] **Step 5:** Frontend: show the learned words, and wire up removal. Take screenshots of the page with mixed words, the tooltip, and after a removal.
- [ ] **Step 6:** Commit in two parts:
  - `feat(vocabulary): learn screen words said twice, block removed ones`;
  - `feat(panel): learned words in My words`.

---

## Finish

### Task 13: Documentation, issues and whole-feature testing

**Files:**

- Modify: `docs/architecture.md` (a "Vocabulary" section, after "Selection", in the same style: what, why, numbers, hooks, on-device checks), the AGENTS.md "Where our code lives" list (add `src-tauri/src/vocabulary/`), the README feature line, `docs/benchmarks/vocabulary.md` (final numbers).

- [ ] **Step 1:** Write the docs. The architecture section lists every upstream hook with its file:
  - `lib.rs` (mod, manage, commands);
  - `actions.rs` (begin, take_ticket, second_pass, on_dictation_typed);
  - `utils.rs` (on_cancel);
  - the transcription manager signatures that gained `vocab`;
  - `post_process_transcription_text`'s `terms` parameter;
  - `settings.rs` (`screen_words_enabled`);
  - `settingsStore.ts`, PanelApp and GeneralPage.
- [ ] **Step 2:** Stress and end to end, with the real app built at low priority:
  - `--transcribe-file` on every fixture clip with My words set, through the real binary. Results must match the harness.
  - The switch-toggling stress is covered by Task 9's `toggling_during_capture_is_safe`. The CLI path has no ticket, so toggling there would prove nothing.
  - A 1,000-word My words list: the panel stays responsive (screenshot plus timing of add and remove), and dictation still caps at 100.
  - A malformed `vocabulary.json` and a read-only app data directory: the app starts and logs, and dictation works.
- [ ] **Step 3:** If the owner is away and has agreed, run the recorded live end to end: fixture audio through the mic loopback into Notepad, with `HoldTrial` from `scripts/ondevice/OnDevice.cs`, and the screen switch on. Otherwise list it as pending in the final report.
- [ ] **Step 4:** Run the final whole-branch review on the most capable model, then fix what it finds.
- [ ] **Step 5:** GitHub:
  - Push.
  - Open a PR `feat/vocabulary` → `main`. The description ends with "🤖 Generated with [Claude Code](https://claude.com/claude-code)" and the session link.
  - Wait for CI to pass.
  - Comment on issue #2 with the link, and close it when merged.
  - Open follow-up issues: "Learn words from edits after paste", "OCR fallback for apps without accessibility text", "Correct the live preview", and "Real-voice evaluation clips".
- [ ] **Step 6:** Commit: `docs(vocabulary): architecture, README and benchmark`.

---

## Owner principles

- **Documentation.**
  - `docs/architecture.md` (Vocabulary section), `docs/benchmarks/vocabulary.md`, AGENTS.md (code location), README, THIRD_PARTY_NOTICES.md (wordfreq data), and the spec and plan.
  - Each task's commit keeps the docs it touches current.
- **Parsimony.**
  - **No new engine.** The decoder boost already exists; the new runtime code is one corrector and one capture worker. An LLM step, OCR, a beam-search decoder and a tunable boost are all deferred behind evidence.
  - **Few new pieces.** One new crate (`rphonetic`, to avoid hand-writing Double Metaphone) and two data files. The frequency lists are embedded rather than loaded at runtime.
  - **Two persistence choices with a reason.** The settings struct gains one field. `vocabulary.json` exists only because the reviewed race with whole-struct settings writes makes a separate owner necessary.
- **Modularity.**
  - All logic is in `src-tauri/src/vocabulary/`, with hooks in upstream files of a few lines each.
  - Stages ship in order (S1 → S4), each behind its gate.
  - Tasks map to commits one to one, or to the small groups named in each task, so every feature is traceable and revertible.

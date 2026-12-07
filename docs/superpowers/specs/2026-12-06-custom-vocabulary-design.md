# Custom vocabulary and screen words: design spec

Date: 2026-12-06. Revision 4, after the Task 6 benchmark. Revision 3 came after two adversarial reviews against the code.

Revision 4: section 5.6 learns only from the decoder's own evidence and never learns common words. The S4 replay learned 8 near-collision insertions that the phonetic rule repeats, such as Marjanac → Marjanovic. The before and after are in [docs/benchmarks/vocabulary.md](../../benchmarks/vocabulary.md#s4-learning-replay). Section 5.7 now describes the corrector that ships. The Task 6 benchmark added four rules, marked **[rev 4]**: a short common onset, one long key, numbers compared with their letters, and two common words run together counting as ordinary. It also added the known-word guard. The reasons and the data behind each rule are in [docs/benchmarks/vocabulary.md](../../benchmarks/vocabulary.md#deviations-from-the-spec). The onset and short-key rules loosen gates, so they are to be re-evaluated on real-voice clips (7.5). The onset rule caused the holdout2 insertion "La Chepelle" → Lachapelle.

Revision 5, from the owner's first real use: a project name shown on screen as "Unisam Admin" (a WhatsApp group), `Unisam2025` and `UNISAM-MVP-Backend` (a GitHub page) was never spelled right, because extraction kept only those whole forms and the person said "Unisam". Section 5.4 now also takes the name out of such forms, and section 5.7's same-letters rule rebuilds a long rare word the transcriber split ("Uni Sam"). Both are marked **[rev 5]**. On holdout2 the recall, insertions and WER are unchanged, and the over-correction corpus still has 0 false changes in 10,000 sentences.

Revision 6, from the owner's second round: `CHUS`, said in Spanish, came out as "choose", which the corrector protected as a common word; and the repository `Izluks-Media-Engine`, said as "Islux", was too far in spelling. Section 5.7 now treats an English-only common word in a Spanish sentence as uncommon, and counts `x` as `ks` in spelling distance. A later report added `fachapobre` from a Reddit page, heard as "facha pobre" and "Fachabore": a rare word made of two common words now lines up with those two words said apart, and two words run together count as common only when both are of one language. Both are marked **[rev 6]**. On all three halves recall is unchanged or one clip better, and the over-correction corpus still passes its gate (0, 1 and 0 false changes in 10,000 sentences; the one is `Iñaki` for "Anki" on dev, there before this revision). English recall on holdout2 rose from 41 to 42 of 52 with boost, and from 37 to 39 with the corrector alone.

Status: the owner made the builder the lead for this feature ("write the spec, read it and critique it, iterate"). Choices the owner made are marked **[owner]**. Choices the builder made are marked **[builder call]**.

Background: [docs/reports/Custom vocabulary and screen context.md](../../reports/Custom%20vocabulary%20and%20screen%20context.md) covers industry practice, evidence and failure modes. GitHub issue #2 tracks the feature.

## 1. Intent

Dictation gets names and jargon wrong: startup names, colleagues' surnames, product names, code identifiers. The owner wants the app to pick those words up from what is on screen, so they are spelled right without typing a list **[owner]**.

The owner's example **[owner]**: at time t the owner dictates on page p, which shows a rare startup name. At t+1 the owner dictates on page k, which doesn't show the name, and says it. It should still come out right.

Screen text is read only when a dictation starts, and only from the window being dictated into. The app never watches windows in the background, so a page the owner only looked at, without dictating there, is never read [builder call].

Who it is for: the owner first, then friends. Local only. English and Spanish, with English tuned first.

### Spike result (2026-12-06)

18 Kokoro-synthesized clips (12 English, 6 Spanish) were run through Parakeet TDT 0.6B v3 on the RTX 5070, with and without the 19 rare terms as `RunOptions::vocabulary`:

| Clip                     | No list                | With list                    |
| ------------------------ | ---------------------- | ---------------------------- |
| Zyphrex                  | Xyphrex                | Xyphrex                      |
| Qwen / Llama             | QN / LAMA              | QN / **Llama**               |
| Okonkwo                  | Akonquo                | Akonquo                      |
| Tadhg                    | Tag                    | Tag                          |
| useEffect / PanelApp     | Use Effect / Panel app | **UseEffect** / **PanelApp** |
| es: Zyphrex              | Cifrex                 | Cifrex                       |
| es: Nuvexa               | Nubexa                 | Nubexa                       |
| es: Vagnoni / Brightloom | Pagnoni / Brictloum    | Pagnoni / **Brightloom**     |
| es: Qwen                 | Quen                   | Quen                         |
| es: Xabier / Halcyra     | Xavier / Alcira        | Xavier / Alcira              |

- **No harm to plain sentences.** Six control sentences came out identical with and without the list.
- **The boost alone is not enough.** It fixed 4 of 14 errors. It only completes a term whose first token the model already picked. Most remaining errors sound like the term (Cifrex/Zyphrex, Nubexa/Nuvexa, Alcira/Halcyra, Quen/Qwen), so a sound-alike corrector is needed.
- **Some misses are correct behavior.** "Tag" and "Xavier" are real words. Replacing them would be wrong whenever the speaker meant them.
- **The boost changes case.** It produces "UseEffect" (the boost scores capitalized and uncapitalized first tokens alike: `transcribe-cpp-sys 0.5.0, arch/parakeet/model.cpp` around 798–870).

## 2. Goals, non-goals, anti-goals

Goals, in shipping order. Each stage ships only after passing its gate (section 7) **[builder call]**.

- **S1. My words and the corrector.**
  - A list in the panel to add, see and remove words.
  - After transcription, a sound-alike corrector replaces a span that sounds like a listed word with the word spelled exactly as listed. The span must not be a common word.
  - Comes with a repeatable evaluation.
- **S2. Words on screen.** When the user switches it on, each dictation reads the app it is dictating into: the focused field, the window title and the visible window text. It picks out rare words for that dictation.
- **S3. Recently seen.** Rare words from earlier dictations' screens keep helping later dictations in other apps **[owner]**.
  - They live in memory only.
  - They expire after a few hours.
  - They are wiped when the app quits or the switch is turned off **[owner]**.
- **S4. Learned words.** A screen word the user really says is saved for good. It shows in My words marked "learned" and can be deleted. A deleted word is never learned again **[owner]**, with safeguards against learning the app's own mistakes (section 5.6).

Non-goals (this iteration):

- Learning from the user's own edits after a paste. That is a follow-up issue.
- OCR. Accessibility text comes first. OCR is a fallback only if measurement shows a gap in apps the owner uses.
- A new decoder (sherpa-onnx beam search) or a tunable boost score.
- Vocabulary candidates for the cleanup LLM. Only if the evaluation shows errors the corrector cannot fix.
- Domain-name extraction (`brightloom.io` → Brightloom). It needs an invented capitalization.
- Screen words for streaming models. They set their options before any audio, and Parakeet's streaming API ignores vocabulary. The default Parakeet TDT is not streaming: it uses the app's preview.
- macOS and Linux capture. The code stays portable, and capture returns nothing there.

Anti-goals (failure even if it "works"):

- **Changing a correct word.** A list word must never replace something the speaker said ("tag", "get data", "a lot to do", "Bagnoli", "GPT 5").
- **Screen text leaving memory.** Screen text or terms must never leave the machine, reach a log, or reach a file. The exception is learned words, which are saved by design.
- **Reading passwords.** Password fields, password managers and private browsing windows are never read.
- **Slower dictation.** Capture never delays the paste, and the corrector costs at most 2 ms.
- **Interfering with the desktop.** Capture never steals focus, touches the clipboard or sends keys.
- **The app learning its own mistakes.**
- **A settings-heavy feature.** It is one list and one switch.

## 3. Constraints and facts from the code

**The engine.** transcribe-cpp 0.5.0 (GGUF, Vulkan).

- Parakeet TDT takes `RunOptions::vocabulary` as a greedy phrase boost, with a fixed score of 3.0 applied after a term's first token.
- Whisper-family models take the list as a prompt and truncate it from the end. A term that renders a control token fails the whole Whisper run (`transcribe-prompting.cpp`).
- Parakeet logs any term it cannot tokenize, with its text, at WARN. That log reaches the app log through the engine worker.

**Existing behavior to keep:**

- `settings.custom_words` reaches the engine through `vocabulary_for_model` in `run_setup` (`managers/transcription.rs`).
- `run_setup` is shared by dictation (batch, chunked, preview tails) and also by history re-transcribe, the CLI `--transcribe-file` and background file jobs.
- Handy's fuzzy fallback (`audio_toolkit::text::apply_custom_words`) runs only when the words were not sent to the model.
- `echoes_vocabulary` drops a transcript that reads back the list in order.
- Handy's Advanced page edits `custom_words`, sends the whole list, and strips `<>"'`.

**Settings writes.** Settings are read, modified and written whole, with no lock (`settings::get_settings` / `write_settings`). Writing settings from the paste thread races with the UI.

**UI Automation.**

- `selection/uia.rs` runs UIA on one worker with a 100 ms caller timeout. A cold start can block the caller for up to 2 s, and a timed-out worker is abandoned. That worker serves read aloud.
- Querying Chromium or Electron through UIA turns on their accessibility tree for the rest of the process's life.
- `FindAll` has no element limit.
- `GetFocusedElement` is global, not per window.

**Live preview.** For non-streaming models, the preview resolves run options once, at its first tail decode (at least 0.5 s of audio). The final decode resolves them again.

**Concurrency.** The paste thread can outlive the dictation's finish guard, so a new dictation can start before the previous one's post-paste work runs (`actions.rs`). Any per-dictation state must be a ticket owned by that dictation, as cleanup's `take_ticket` is (`cleanup/dictation.rs`), not a shared global.

**Code placement.** Fork code goes in our own modules, with small hooks in upstream files (AGENTS.md). One minimal feature per commit.

## 4. Approaches considered

1. **Decoder boost only.** Free and already wired. The spike shows it fixes about 30% of errors.
2. **Boost plus a deterministic phonetic corrector with strict gates (chosen) [builder call].**
   - Microseconds per dictation, testable offline, and every change is explainable.
   - Phonetic matching alone cut named-entity errors by about a fifth in the research (32.3% to 25.3%).
3. **Boost plus LLM correction with candidates.**
   - The research shows gains only with fine-tuning or carefully filtered candidates. Text-only correction broke 13–32% of correct transcripts, and there is no evidence at 4B parameters.
   - It adds latency and a second prompt.
   - Deferred behind the evaluation.
4. **A new decoder (sherpa-onnx TDT beam search with hotwords).** About twice the boost's gain in the published numbers, but a second inference stack with its own exports and GPU setup. Out of scope while approach 2 meets the gates.

## 5. Design

All new logic lives in `src-tauri/src/vocabulary/` **[builder call]**. Submodules:

| Submodule    | Responsibility                            |
| ------------ | ----------------------------------------- |
| `terms.rs`   | Term validation and the common-word lists |
| `correct.rs` | The corrector                             |
| `active.rs`  | The per-dictation list and its ticket     |
| `capture.rs` | UIA capture, Windows only                 |
| `extract.rs` | Picking rare words from screen text       |
| `memory.rs`  | Recently seen words and recent pastes     |
| `learn.rs`   | Learned and blocked words                 |

### 5.1 Terms

A term is a string spelled as the user or the screen spells it.

**Valid terms** [builder call]:

- 1–40 characters, after trimming and collapsing spaces.
- Only ASCII letters, the Latin-1 and Latin Extended-A letters used by Western European languages, digits, spaces and `- _ . '`.
- At least one letter.
- An on-device test encodes every allowed character through Parakeet's tokenizer. Any character it can't write is removed from the allowed set.

Anything else is rejected before it reaches the engine. This keeps out terms Parakeet would log and terms that would break Whisper prompts.

**Common words.** A term or span is _common_ if it is among the 30,000 most frequent English or Spanish words. The comparison is lowercase and accent-folded.

- Source: wordfreq or an equivalent frequency list. The plan confirms the license (CC-BY-SA 4.0 is acceptable for a bundled data file with attribution in THIRD_PARTY_NOTICES.md).
- Shipped as a compressed resource and loaded once, lazily.

**All-common compound.** A term is an _all-common compound_ if every one of its spoken parts is common. Spoken parts come from splitting camelCase, PascalCase, snake_case, kebab-case and spaces. Examples: `getData`, `isOpen`, `README`, `TODO`, `LOGIN`, `panel app`.

### 5.2 The active list and the dictation ticket

**The ticket.** When the dictation shortcut is pressed, `vocabulary::begin(app)` creates a ticket, `Arc<Ticket>`, with a generation number. It starts screen capture if the switch is on. The ticket's slot is filled when capture finishes, and an empty slot is read without blocking.

The same handle reaches every reader of this dictation:

- the live decoder, including preview tails and chunks (`start_stream`);
- the final transcription (`transcribe_recording`);
- `post_process_transcription_text`, which gains the list as a parameter, also for `job.rs`;
- cleanup's second pass;
- learning after the paste.

A cancel drops the ticket, and a capture that finishes for a dropped or older generation is discarded. Recently seen is updated from the ticket at stop, never on cancel.

**When the list is read.** `active_terms(ticket, settings) -> Vec<String>` reads the ticket when it is called:

- **Boost:** the decoder uses the list its run options were set up with. That is the preview's first tail decode, or a long dictation's first chunk, or the final batch decode.
- **Corrector and learning:** they use the list read at stop. It is stored with the dictation and passed along explicitly.

Priority order, with case-insensitive deduplication. Places 2 and 3 are reserved so the owner's t/t+1 example always gets room [builder call]:

1. Screen words from this dictation: up to 20.
2. Recently seen words: up to 15, newest first.
3. My words (`custom_words`): newest first, meaning last in the stored list first.
4. Learned words: most recently used first.

The total is capped at 100 [builder call]. The evaluation tests 25, 50, 100 and 200 terms.

**Boost list versus correction list.** All-common compounds from screen, recent or learned sources are never boosted and never corrected toward; they are dropped at extraction (5.4). My words can be anything valid: the user asked for them.

**Paths without a ticket.** History re-transcribe, the CLI and background file jobs use My words plus learned words only. They never use screen state.

**Which words reach the decoder** [builder call]:

- **Phrase-boost models (Parakeet TDT/RNN-T)** get the whole active list.
- **Prompt models (Whisper and the other families that take the list as a prompt)** get My words only. Screen, recent and learned words go to the corrector only.

This keeps screen text out of prompts, where a silent clip could be answered with those words.

**Echo check.** `echoes_vocabulary` keeps checking `run_options.vocabulary` as today. For prompt models that list is My words, as it is today. A boost model cannot read its list back.

**Hook.** `vocabulary_for_model` receives the list for the loaded model's kind (above) in place of `settings.custom_words`.

### 5.3 Screen capture (S2, Windows)

**Worker.** Capture gets its own UIA worker thread, separate from read aloud's, with its own COM MTA and `CUIAutomation8`.

- The worker is started lazily on the first capture after the switch is turned on. That first dictation may get no screen words.
- If the previous capture is still running, the new dictation skips capture.
- The shortcut thread never waits for it.
- A capture that is not done 150 ms after the press is dropped, and the dictation runs without screen words [builder call].
- UIA connection and transaction timeouts are set to 1 s, as in selection.

**What it reads.** Each item is bounded:

1. **Foreground window.** Title (`GetWindowTextW`) and executable name. The capture function receives the window handle and focused element, so tests can pass a window they own.
2. **Focused element**, if its process is the foreground window's process.
   - A password field (`UIA_IsPasswordPropertyId`) aborts the whole capture: nothing is read.
   - Otherwise read up to 2,000 characters before and after the caret. The range comes from `TextPattern.GetSelection()` and is expanded with `MoveEndpointByUnit(Character)`.
   - Fallback: `ValuePattern.Value`, truncated to 4,000 characters.
3. **Visible text.** A breadth-first walk with a cached `TreeWalker` (ControlView). It starts at the focused element's nearest Document or Pane ancestor (the page or the conversation, not the browser's tabs and toolbars), then covers the rest of the window if budget remains. It reads Name and, for edit and document elements, Value.
   - Skipped: off-screen elements, password elements and their subtrees.
   - It stops at 300 elements, 20,000 characters or 120 ms, whichever comes first [builder call].
   - The walk checks its budget between calls, so it never starts unbounded work like `FindAll`.
   - A worker that is still inside a call 5 s after its capture started is abandoned, and the next capture starts a new one. A target app that ignores UIA's timeouts can't stop capture for good.

**Exclusions.** Capture returns nothing [builder call] when:

- **Private browsing:** the title contains "InPrivate", "Incognito", "Incógnito", "Private Browsing", "Navegación privada", "Navegación InPrivate" or "Ventana privada". The plan verifies Edge, Chrome and Firefox titles in English and Spanish.
- **A password manager:** the executable is `1Password.exe`, `Bitwarden.exe`, `KeePass.exe`, `KeePassXC.exe`, `Dashlane.exe`, `LastPass.exe`, `Enpass.exe`, `NordPass.exe` or `ProtonPass.exe`.
- **The app itself.**

**Accessibility cost.** The first capture in a Chromium or Electron app turns on its accessibility tree for that process. The plan measures that app's CPU and memory before and after the first capture (Chrome, Edge, VS Code, Slack or Discord if installed), and the docs record the result.

- If the cost is large (over 10% CPU sustained or over 300 MB), visible text is limited to the focused element's nearest Document or Pane ancestor for those apps.
- The switch's description says screen reading may make some apps use a little more memory.

**Logging.** Method, element count, characters read, number of terms and time, at debug level. Never text, terms or the executable name.

### 5.4 Picking rare words (`extract`, S2)

Input is the captured text, tagged by source (field, title or window). Output is up to 20 valid terms.

**Candidates:**

- Capitalized words, and runs of up to 3 capitalized words ("Halcyra Health"), not at the start of a sentence unless they recur elsewhere. **[rev 5]** A run that ends in a common word also gives the names before it ("Halcyra" from "Halcyra Health", "Unisam" from "Unisam Admin"): people say the name alone.
- **[rev 5]** The name inside a compound token: the letters before a trailing number (`Unisam` from `Unisam2025`) and the parts of a hyphenated word (`UNISAM` from `UNISAM-MVP-Backend`), when each is a rare word of at least 4 letters by the same rules. `RTX` in `RTX5070` is too short and stays out.
- Identifiers: camelCase, PascalCase, snake_case and kebab-case.
- Words of 4 or more letters that are not common.

**Dropped:**

- All-common compounds.
- Common words.
- Anything with 5 or more digits.
- Tokens that mix letters and digits, except a trailing run of up to 4 digits (`RTX5070` is kept, `Hunter2xyz` is dropped).
- Tokens of more than 30 characters.
- Single letters.
- ALL-CAPS words longer than 6 letters.
- Email addresses and URLs, whole.
- A word whose number of occurrences in the capture is at most its number of occurrences in the text this app pasted in its last 20 dictations. A small in-memory store of those texts handles this, so the app's own earlier misrecognitions ("Cifrex") never become terms.

**Known loss.** Identifiers made only of common words (`useEffect`, `PanelApp`, `handleClick`) are all-common compounds, so screen capture drops them. This is deliberate: boosting them would turn spoken "use effect" or "get data" into code everywhere. Users add the ones they want to My words, which accepts anything valid. The evaluation scores identifier terms by source so the loss is visible.

**Ranking.** score = source weight (field 2, title 2, window 1) × (1 + ln occurrences) [builder call]. Ties go to the earlier position. Weights are fixed, not tuned.

### 5.5 Recently seen (S3)

- Up to 50 terms, each with the time it was last seen.
- A term expires 4 hours after it was last seen [builder call].
- Updated at stop with the extracted terms from that dictation's capture. A cancelled dictation adds nothing.
- Memory only. Cleared on quit and when the switch is turned off.

### 5.6 Learned and blocked words (S4)

A term is learned after a paste when all of these hold [builder call]:

- it is a screen word, from this dictation or recently seen;
- it appears as a whole word in the pasted text of at least 2 different dictations since the app started. The count is kept in memory. **[rev 4]** A dictation counts only when the term reached the paste without the corrector's phonetic rule: the decoder or boost wrote it, or the same-letters rule restored its spelling. If the phonetic rule wrote the term anywhere in that dictation (the first pass or cleanup's second pass), the dictation doesn't count for it. Phonetic fixes have only S1's insertion precision, and permanent state needs the decoder's own evidence;
- each of those dictations was in a different window, or at least 10 minutes apart. Repeating one sentence in one place doesn't count twice;
- it is not in My words, learned words or blocked words;
- **[rev 4]** it is not a common word or an all-common compound. Extraction already drops those (5.4), but learning checks again rather than rely on it.

This keeps the owner's example working: the word helps right away through recently seen, and is saved once it has come up again. A single wrong correction is never stored. Because a wrong correction can repeat, the S4 gate replays near-collision clips repeatedly to check that nothing is learned from them.

**Storage.** Learned and blocked words live in their own file, `vocabulary.json` in the app data directory, owned by `learn.rs`. They are not in the settings struct.

- `learn.rs` is the only writer: under a mutex, by atomic replace (write a temporary file, then rename).
- The panel reads and changes them only through `learn.rs` commands (`list_learned_words`, `remove_learned_word`), never by writing a whole list. So the UI and learning can't overwrite each other.
- Learned words: up to 200 terms; the least recently used fall off. Recency is tracked in memory and saved only when the list itself changes.
- `custom_words` stays in settings and is never reordered by the app.

**Blocking.** Deleting a learned word blocks it. The block list stores a salted SHA-256 of the case- and accent-folded word, never the word itself, up to 500 entries. The salt is random, made on first use and kept in `vocabulary.json`. Extraction and learning skip blocked words.

### 5.7 The corrector (`correct`, S1)

**Where it runs:**

- On the final transcript of every dictation, with its stop list, and on ticketless paths with theirs.
- At the point where Handy's `apply_custom_words` runs today, and in its place whenever it runs. Handy's `word_correction_threshold` setting stops having an effect.
- A second time on the cleanup output. That result is what is pasted, and what history stores as `post_processed_text`.

Handy's own post-processing path (`transcribe_with_post_process`) skips our cleanup, so it gets the first pass only.

1. **Tokenize** into words with their punctuation and spacing. Terms are split into spoken parts the same way (5.1).
2. **Same letters, different form.** A span whose letters and digits equal a term's, ignoring case, spaces, hyphens and underscores ("Use Effect", "UseEffect", "use-effect"), is replaced by the term as spelled. Whether the term may be an all-common compound depends on its source (5.2).
   - More than one word must line up one to one with the term's spoken parts, so "de los" is never `Delos` and "in a" is never `Ina`. **[rev 5]** Except that a one-word term of at least 6 letters that is not common, not two common words and not a known word may be rebuilt from any split, when the transcriber wrote the span as a name: a word after the first is capitalized, or a word is not common. "Uni Sam" and "un ISAM" become `Unisam`; "a lot to" never becomes `Alotto`. **[rev 6]** Such a word that is two common words of one language, each of at least 4 letters, lines up with those two words instead, with no name signal needed: "facha pobre" becomes `fachapobre`, "not able" never becomes `Notable` (a common word).
3. **Phonetic match.** For 1–3-word spans that do not start or end with a common word, and whose numbers (if any) equal the term's:
   - **Numbers [rev 4].** Each run of digits is compared together with the letters right after it: "4o" in GPT-4o, "2b" in Gemma 2B, "5070" in RTX 5070. So "GPT-4" never becomes GPT-4o.
   - **Short common onset [rev 4].** A span of 2 or 3 words may start with a common word of at most 2 letters when the rest is not common and the whole span is within 0.2 in spelling distance ("PR Zybilski" for Przybylski). To be re-evaluated on real voices (7.5).
   - **Two common words run together [rev 4].** For this rule, a token that is two common words of at least 4 letters each, run together, counts as common ("Superbase" for "super base"). **[rev 6]** Both words must be common in the same language, so "Fachabore" (Spanish "facha", English "bore") is a name. The same-letters rule (2) still treats it as a name.
   - **Known-word guard [rev 4].** A span the transcriber wrote as real words is never respelled by sound. That is a span where every token is common or known, and at least one is known. A token is known when it has no digits, at least 5 letters (`min_known_letters`), and a Zipf frequency of at least 2.0 (`min_known_zipf`) in the bundled lexicon `known_words.txt`. The lexicon holds wordfreq's English and Spanish words beyond the common lists.
   - **English words in Spanish [rev 6].** In a Spanish sentence (at least 2 words common only in Spanish, and more than twice as many as those common only in English), a word common only in English does not count as common, for this rule and the onset rule. "Esto es una prueba para ver si choose es capturado" gives `CHUS`; "You can choose the color" is unchanged.
   - English key: a Double Metaphone primary or alternate key per word, joined.
   - Spanish key: lowercase, accents folded, with b/v merged, c before e or i and z merged to s, h dropped, ll and y merged, qu and k merged, then repeated letters collapsed.
   - The plan compares two variants on the evaluation: English keys only, and both languages. It keeps both only if Spanish recall improves without new false corrections. What ships uses English keys only (`phonetic.rs`).
4. **Accept** when two conditions hold. Thresholds are tuned on the tuning half of the evaluation and frozen by tests.
   - **Keys.** The edit distance between the keys is at most 1 when at least one of the two keys has 4 or more characters, and 0 when both are shorter. **[rev 4]** One long key is enough; before, both keys had to be long. To be re-evaluated on real voices (7.5).
   - **Spelling.** The normalized spelling distance is at most 0.5. When the keys differ, it is at most 0.4 (`max_spelling_distance_near_key`, added by the benchmark). **[rev 6]** `x` counts as `ks` in it, so "Islux" is as close to `Izluks` as it sounds.
5. **Choose.** The closest match wins; on a tie, the span that covers more words. Spans never overlap or cross punctuation.
6. **Spell exactly as listed**, with no case changes. The punctuation around the span stays.

### 5.8 UI (tray panel)

Settings › Dictation gets two rows.

**"My words"** opens a sub-page.

- Grey line: "Names and terms to spell right · N words".
- Sub-page:
  - An input with an Add button. Enter adds. Apostrophes are allowed, and duplicates are checked case-insensitively.
  - The list, newest first. Each word has a remove (×) button.
  - Learned words carry a small "learned" tag, with the tooltip "Picked up from your screen". Removing one blocks it from being learned again.
  - An empty state: "Add names, products or jargon that dictation gets wrong."
  - A grey note when the user has more words than the list can use: "Only your newest words are used."

**"Use words on screen"** is a switch, off by default.

- Grey line: "Spells names from the app you're dictating into and remembers them for a few hours. Never reads passwords. Nothing leaves this computer."
- Turning it off clears recently seen.

**Copy and screenshots.**

- Copy is in English and Spanish. Other locales get the English text as placeholders if `check:translations` requires the keys.
- Screenshots of every new state go in `docs/screenshots/`, at 100% and 150% scale and in dark mode.

**Settings fields:**

| Field                        | Change                      |
| ---------------------------- | --------------------------- |
| `custom_words`               | Existing, unchanged on disk |
| `screen_words_enabled: bool` | New, default `false`        |

Learned and blocked words live in `vocabulary.json` (5.6), not in settings. Handy's Advanced "Custom words" control still edits `custom_words`.

### 5.9 Live preview

The preview gets the active list at its first tail decode. If capture is not done by then, the preview runs without screen words, and the final decode uses them. Preview text is not corrected in this iteration [builder call]: what is pasted is what counts, and the preview path stays untouched.

## 6. Privacy

- **Captured text.** It exists in memory only, for the dictation that captured it. Extracted terms survive in recently seen (memory) and, after the learning rules, in learned words (`vocabulary.json`).
- **Logs.** No text, terms or app names are logged. Terms are validated before reaching the engine, so the engine's warning cannot print one.
- **Exclusions.** A focused password field aborts the capture. Password elements, private browsing windows and password managers are skipped.
- **Defaults and controls.**
  - Off by default.
  - Turning it off clears recently seen.
  - Deleting a learned word blocks it.
- **Network.** Nothing new uses it.

## 7. Evaluation and gates

### 7.1 Fixtures

`scripts/make_vocab_fixtures.py` uses Kokoro. The WAVs are git-ignored; the manifest is checked in.

- **The term list.** About 60 rare terms, fixed before any tuning: English names, Spanish names, startups, products and code identifiers. They are split at random into a tuning half and a gate half.
- **About 160 clips** over 4 English and 2 Spanish voices:
  - 70 term clips;
  - 50 neutral clips:
    - 25 with near-collision common words ("tag", "get data", "a lot to do", "read me", "log in", "panel");
    - 15 with unlisted rare names that sound like listed ones ("Bagnoli");
    - 10 with digits near listed ones ("GPT 5" against GPT-4, "RTX 5080" against RTX 5070);
  - 20 Spanish clips with English terms;
  - 20 control clips with no terms.
- **Per clip:** reference text, the terms it contains and a simulated screen text.

### 7.2 Harness

`examples/bench_vocab.rs` runs the real model and the real `vocabulary::correct`.

**Configurations:** none, boost only, corrector only, and boost plus corrector. Each runs at list sizes 25, 50, 100 and 200; extra terms are drawn from a pool of realistic distractors.

**Metrics:**

- term recall, exact spelling, reported separately for first-sound errors and common-word collisions;
- wrong insertions per clip;
- non-term WER;
- repaired and damaged words, against the baseline;
- corrector time.

### 7.3 Over-correction corpus (text only)

At least 5,000 English and 5,000 Spanish real sentences are run through `correct` with 100-term lists.

- **Sentences:** a Tatoeba snapshot (CC-BY 2.0), downloaded once and kept in the git-ignored `.bench/`. The SHA-256 is recorded in the benchmark doc, because Tatoeba's exports change. The owner's local history transcripts are added if present. The run is local and never committed.
- **Lists:** two kinds. Synthetic term lists, and lists extracted from real captures of pages the owner uses.

Every change the corrector makes there is a false positive, except where the sentence contains the exact term.

### 7.4 Full pipeline

An on-device ignored test, `vocabulary_pipeline_on_device`, runs the clips through decode, correct, cleanup and correct, and checks that cleanup keeps the terms.

### 7.5 Real voices

30–50 clips of the owner (and a friend if available) reading prepared sentences. This needs the owner, so it is asked for at the end. The synthetic results stand without it but are labeled synthetic.

### 7.6 Gates

**S1** passes on the gate half at list size 100 with boost plus corrector when:

- English term recall is at least 85%;
- Spanish term recall is at least 70%, excluding terms that collide with common words by design (reported separately);
- there are 0 wrong insertions in neutral and control clips;
- the over-correction corpus has at most 1 false change per 2,000 sentences;
- non-term WER is no worse than baseline by more than 0.5 points;
- the corrector takes at most 2 ms (p95).

At 200 terms, wrong insertions must stay at 0. If they do not, the cap stays at 100 and a test pins it.

Recall is reported with 95% Wilson intervals. With about 35 term clips in the gate half, a recall figure is only good to about ±12 points, so the gates read the point estimate and the report shows the interval.

**S2** passes when:

- capture takes at most 150 ms (p95) in Notepad, Edge, Chrome, VS Code and Explorer, plus Word, Slack and Discord if installed; apps that miss it are listed in the docs;
- for the pages in the on-device test, the 20 extracted terms include every planted name, and at most 5 of them are junk (a word a person would not consider a name or term);
- on 5 real pages from apps the owner uses, the junk rate is reported;
- the over-correction corpus with lists extracted from those real captures meets the S1 false-change limit;
- the accessibility cost has been measured and documented.

**S3** passes when:

- a simulated session (dictate on page p, which shows the term, then dictate on page k, which doesn't, saying it) recovers the term;
- expiry and clearing work, tested with an injectable clock.

**S4** passes when:

- unit tests cover every learning rule, the block list (hashes only), and the UI removing a word while a paste learns one (neither change is lost);
- replaying the near-collision clips 5 times with the colliding term on screen learns nothing ("Bagnoli" spoken with Vagnoni on screen);
- the over-correction corpus run with learned lists still passes.

### 7.7 Capture tests

- **Unit tests:** pure functions for extraction, exclusions, private-browsing titles, the token rules and password abort (with a fake focused element).
- **On-device ignored test:** a background Notepad and a local HTML page in Edge with planted names. It never takes focus, and calls `capture(hwnd, element)`.
- **Stress:**
  - a test window with a blocked message loop must cost one dropped capture, with no hang and no cold-start stall on later dictations;
  - a 50,000-element page;
  - 100 rapid dictations;
  - the switch toggled during capture.

### 7.8 User-level checks

- **Panel:** screenshots of every new state.
- **End to end:** audio fixture through the real app into Notepad. It injects keys and plays audio, so it runs only when the owner is away.
- **Otherwise:** `--transcribe-file` exercises the ticketless path.

## 8. Documentation

- `docs/architecture.md`: a new "Vocabulary" section, plus hooks.
- `docs/benchmarks/vocabulary.md`: method, results, cap and threshold decisions, and the accessibility cost.
- `THIRD_PARTY_NOTICES.md` and `licenses.rs`: the word-frequency data.
- README: one line under features.
- GitHub: close issue #2 when S1–S4 ship, and open follow-ups for learning from edits after paste, OCR fallback and correcting the live preview.

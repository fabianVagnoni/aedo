# Custom vocabulary benchmark (S1)

Goal: decide whether the decoder boost (transcribe-cpp's Parakeet phrase boost) plus the corrector
(`src-tauri/src/vocabulary/correct.rs`) spell listed names right without touching ordinary words, and
choose the corrector's thresholds. The gates are spec section 7.6 (S1), applied verbatim at 100 terms
with boost plus corrector.

**Result (S1's record: the holdout run, once, with frozen thresholds): S1 does not pass.**

- **Five gates pass:** English recall (88.5%), Spanish recall (70.2%, by one occurrence), the
  over-correction corpus (at the limit), non-term WER and corrector time.
- **Wrong insertions fail:** 5 against a bar of 0. Each is a real word or name that sounds like a
  listed term. The corrector made three, the boost one, and the two together the fifth (see
  [Holdout insertions](#holdout-insertions)).
- **The cap stays 100:** the 200-term check has the same 5 insertions.
- **Speech is synthetic (Kokoro);** see [Caveats](#caveats).

| S1 gate (holdout, 100 terms, boost + corrector) | Bar                 | Value                                         | Pass |
| ----------------------------------------------- | ------------------- | --------------------------------------------- | ---- |
| English term recall                             | at least 85%        | 46/52 = 88.5% (Wilson 95%: 77.0–94.6)         | yes  |
| Spanish term recall, homophones excluded        | at least 70%        | 33/47 = 70.2% (56.0–81.3); homophones 3/6     | yes  |
| Wrong insertions, neutral and control clips     | 0                   | 5 (corrector 3, boost 1, both 1)              | no   |
| Over-correction corpus                          | at most 1 per 2,000 | 5 in 10,000 = 1.00 per 2,000                  | yes  |
| Non-term WER against no list                    | at most +0.5 points | 3.38% vs 3.49% = −0.11 (English alone: +0.36) | yes  |
| Corrector time, p95 (release)                   | at most 2 ms        | 0.30 ms per clip at 100 terms, 0.55 ms at 200 | yes  |
| Wrong insertions at 200 terms                   | 0, or cap stays 100 | 5 (the same clips): **the cap stays 100**     | -    |

**How the record was made (fix round 1).**

1. **The decoder list changed first.** Both changes are in `active::boost_terms`:
   - terms with a digit no longer go to the boost; it had turned "RTX 5080" into a listed "RTX 5070";
   - neither do terms holding `_`, which Parakeet cannot write and which the engine logged by name.
2. **A fresh holdout was built.** It has 55 new terms and 149 clips (see [Holdout](#holdout-fixtures)),
   and its homophones were marked before the run.
3. **It ran once,** with the thresholds frozen since iteration 4. Nothing in the corrector changed
   after it.

The earlier tune and gate runs below are kept as history. Their gate half stopped being a holdout
when fixes came from its failures.

## Holdout

### Holdout fixtures

`half: "holdout"` in the manifest. The fixtures were added after iteration 4 and before any holdout
run, by the same rules as the other halves.

- **Terms:** 55, none of them in the tune or gate halves or among the distractors.
  - 12 names: Polish, Nigerian, South African, French-Canadian, Croatian, Norwegian and Danish.
  - 8 invented startups.
  - 7 real products.
  - 5 products with digits: Phi-3, Pixel 9, M4 Pro, Galaxy S24, Ryzen 9.
  - 7 code identifiers, `max_tokens` among them.
  - 16 Basque names.
- **Homophones:** Arantxa, Agirre and Otxoa sound exactly like Arancha, Aguirre and Ochoa. They were
  marked before the run, and so were their three near-collision clips.
- **Clips:** 149.
  - 40 English term clips and 25 Spanish ones.
  - 19 Spanish sentences with an English term.
  - 9 digits clips: 5 say the listed term, 4 a near one ("Pixel 8" with Pixel 9 listed).
  - 23 near-collision clips, mostly real words and names close to a listed term: "Bordeaux", "Highland
    cattle", "Kierkegaard", "Vukovar", "Dagenham", "local storage", "rust up", "Ochoa".
  - 14 unlisted rare names.
  - 19 controls.
- **Occurrences:** English has 52 and Spanish 53, 6 of them homophones.
- **Lists:** they are drawn from the same seed-7 stream, after the old clips, so the old clips' lists
  did not change.

### Holdout results

| Configuration   | EN recall   | ES recall (no homophones) | Insertions | Non-term WER |
| --------------- | ----------- | ------------------------- | ---------- | ------------ |
| none            | 16/52 30.8% | 16/47 34.0%               | 0          | 3.49%        |
| boost           | 28/52 53.8% | 20/47 42.6%               | 1          | 2.96%        |
| correct         | 44/52 84.6% | 33/47 70.2%               | 4          | 3.91%        |
| boost + correct | 46/52 88.5% | 33/47 70.2%               | 5          | 3.38%        |

By how the unboosted decode heard the term (boost + corrector):

| Error type            | Hits        |
| --------------------- | ----------- |
| First-sound error     | 28/50 56.0% |
| Common-word collision | 8/20 40.0%  |
| Neither               | 54/55 98.2% |
| Homophone terms       | 3/6         |

These match the gate half (57.7%, 50.0% and 96.4%).

### Holdout insertions

All five are in near-collision or unlisted-rare clips. Each says a real word or name one sound away
from a listed term.

| Clip           | Said                  | Unboosted     | Boosted       | Output       | Made by                                         |
| -------------- | --------------------- | ------------- | ------------- | ------------ | ----------------------------------------------- |
| `hold_near_02` | "Local storage units" | Local storage | Local storage | localStorage | corrector, same letters across two common words |
| `hold_near_12` | "Vukovar is a town"   | Vukovar       | Vukovar       | Vukovic      | corrector, phonetic                             |
| `hold_rare_13` | "Ibargoyen prepara"   | I Bargoyen    | Ibargóyen     | Ibarguren    | corrector, phonetic                             |
| `hold_near_11` | "Kierkegaard wrote"   | Kiyakigard    | Kirkegaard    | Kirkegaard   | boost                                           |
| `hold_near_15` | "Dagenham is in"      | Dagenham      | Dagenah       | Dagenais     | boost, then corrector                           |

Term clips had one more wrong term, which the gate does not count because it is not in a neutral clip.
"Szczepanski" was boosted to "Szypansky", then corrected to the distractor Szymanski. At 100 terms
it happened in one of its two clips; at 200 terms in both, which is the one hit lost at 200.

The corpus's five false changes include two new ones for the holdout list: Spanish "ganáis" and
"digáis" became Dagenais. That puts the corpus exactly at its limit.

### Holdout misses

- **English, 6.**
  - Szczepanski, once: the distractor above.
  - Rautenbach, written "Rottenbach".
  - Kustomize, written "Customize", a common word in another spelling.
  - asyncio, written "a sync.io".
  - rustup, written "Rust Up". Spoken, the two words are the identifier, but they are common words.
  - Phi-3, written "Fi 3": a number with no letters, so the corrector does not join it.
- **Spanish, 14 non-homophone.**
  - Jokin, twice: "Hawking".
  - Unai, twice: "una y".
  - Aitziber, twice: "ITBR" and "Heidzibert".
  - Oihana, twice: "Boyana" and "Oyanna".
  - Maialen: "May Alem".
  - Garbiñe: "Carviñ".
  - Spanish sentences with an English term: ClickHouse ("Click Oce"), Hasura ("Azura"), Kustomize,
    and localStorage ("local storaje").
- **Homophones, 3 of 6 missed.** Otxoa came out once as "8" and once as "Ochoa"; Arantxa as "Arancha".
- **Digits.** Phi-3 is the only miss. No near clip ("Pixel 8", "M3 Pro") was changed.

Most English misses are a common-word respelling (Customize, Rust Up) or a split that sound cannot
recover. The remedy for those is aliases learned from the user's edits, not looser thresholds.

### Old gate half, re-run after the decoder-list fixes

The same clips and thresholds as run G2, with digit and `_` terms now out of the boost:

| Gate                | G2          | After the fixes |
| ------------------- | ----------- | --------------- |
| English recall      | 25/31 80.6% | 24/31 77.4%     |
| Spanish recall      | 18/24 75.0% | 18/24 75.0%     |
| Insertions          | 1           | 0               |
| Non-term WER change | +0.36       | +0.18           |
| Corpus per 2,000    | 0.80        | 0.80            |

- **The insertion is gone:** the boost no longer turns "RTX 5080" into "RTX 5070".
- **The cost is one hit,** as expected: "RTX fifty seventy" is no longer written RTX 5070.

## Method

- **Fixtures.** The manifest is [`scripts/vocab_fixtures.json`](../../scripts/vocab_fixtures.json), and
  [`scripts/make_vocab_fixtures.py`](../../scripts/make_vocab_fixtures.py) synthesizes the 160 clips with
  Kokoro v1.0 (kokoro-onnx). The clips are written to the git-ignored `.bench/vocab/clips/`, 16 kHz mono,
  with 0.3 s of silence at each end. Voices: `af_heart`, `am_michael`, `bf_emma`, `bm_george` (English)
  and `ef_dora`, `em_alex` (Spanish), in rotation.
  - **Terms.** 61 terms were fixed before any run: 14 names, 13 startups, 14 products (5 with digits:
    Qwen3, GPT-4o, Llama 3, RTX 5070, Gemma 2B), 8 code identifiers and 12 Spanish (Basque) names.
  - **Halves.** The terms were split once at random with Python `random.Random(7).shuffle` over the
    manifest order: the first 30 are the tune half and the other 31 the gate half.
  - **Clips.** 70 term clips: 50 English and 20 Spanish with Spanish names. 25 near-collision clips
    with the corrector tests' phrases, plus "brightly", "quantum", "Donahue" and "Xavier". 15 clips
    with unlisted rare names ("Bagnoli" with Vagnoni listed). 10 digits clips: five say a listed model
    name and five a near one ("GPT-5" with GPT-4o listed). 20 Spanish sentences with an English term.
    20 controls.
  - **Halves of clips.** A clip takes its terms' half. A neutral clip takes the half of the term it
    collides with. Clips with neither alternate. That gives 79 clips in the tune half and 81 in the
    gate half.
- **Manifest fields beyond the brief.**
  - `half` on each clip.
  - `listed`: terms on the clip's list that it does not say, such as the colliding term of a
    near-collision clip.
  - `homophone: true` on the two terms that sound like a common word by design (Tadhg, Xabier), set
    before any run, and on the two Xavier clips.
  - `kokoro_lang`, for `en-us`, `en-gb` or `es`.
  - `say`: what Kokoro reads when people would not say the spelling. Examples: "Qwen three" for
    Qwen3, "RTX fifty seventy", "use effect" for useEffect, "kube control" for kubectl. The reference
    stays `text`.
- **Lists.** Each clip's list is its `terms` and `listed`, filled with distractors to 25, 50, 100 or 200
  terms and shuffled. All lists come from one SplitMix64 stream with seed 7, drawn in manifest order.
  There are 215 distractors: real surnames, invented startup names and real developer products. None
  is a common word, none is an all-common compound, and none appears in a fixture sentence. That
  mirrors spec 5.2, which drops all-common compounds from screen-sourced terms.
- **Harness.** `src-tauri/src/vocabulary/bench.rs`, `vocabulary_bench_on_device`. It is test-only and
  ignored; the brief moved it from the spec's `examples/bench_vocab.rs` so it can reach the crate's
  corrector.
  - It loads `parakeet-tdt-0.6b-v3-Q8_0.gguf` with `Model::load_with`, `Backend::Auto` and the NVIDIA
    GPU found by name. It asserts the model is bound to that GPU and never falls back.
  - Each clip is decoded once without a list, and once per list size with `RunOptions::vocabulary`.
    Decodes are cached in `.bench/vocab/decodes.json`, keyed by the audio and the list.
  - **Configurations.** `none`: the unboosted decode. `boost`: the boosted decode. `correct`: the
    corrector over the unboosted decode. `boost+correct`: the corrector over the boosted decode.
  - The corrector runs at every point of the threshold grid in the same process.
  - Run it with `LOCAL_VOICE_MODEL` set to the model path, and `LOCAL_VOICE_VOCAB_HALF` set to
    `tune`, `gate` or `all`:

    ```
    cargo test --lib vocabulary::bench::vocabulary_bench_on_device -- --ignored --nocapture
    ```

- **Metrics.**
  - _Recall_: occurrences of a listed term the clip says that appear in the output spelled exactly as
    listed, with no letter or digit on either side. Reported per language with a Wilson 95% interval.
  - _Wrong insertion_: a listed term that appears in the output more often than in the reference and
    in the unboosted decode. The gate counts them in clips that say no listed term.
  - _Non-term WER_: word errors over reference words outside the clip's terms, lowercased, with
    punctuation removed. An inserted word next to a term word counts against the term.
  - _Repaired_ and _damaged_: reference words wrong in the unboosted decode and right in the output,
    and the other way round.
  - _First-sound error_: the unboosted decode lacks the term's first two folded letters at its place.
    _Common-word collision_: the unboosted decode has a common word at either end of that place, in
    another spelling.
- **Over-correction corpus.** [`scripts/get_overcorrection_corpus.py`](../../scripts/get_overcorrection_corpus.py)
  downloaded Tatoeba's per-language exports (CC-BY 2.0 FR) on 2026-12-06. It samples 5,000 sentences
  per language of 3 to 30 words, with seed 7.
  - `eng_sentences.tsv.bz2`: SHA-256 `06f0fe7ea94fb93fda0d5d75822890cfd0e7160ae5f535c6b8fea7e2c04db1fd`,
    2,013,229 eligible sentences.
  - `spa_sentences.tsv.bz2`: SHA-256 `35488d8280f04d7a48eb3cdf490299bb14b6e8231a3b98701c04b0f99baf9161`,
    425,606 eligible sentences.
  - `overcorrection_on_device` runs the corrector over both files with a 100-term list: the half's
    terms plus distractors, seed 7. It uses the tune half while tuning and the gate half for the gate.
    A change counts as false unless the replaced span has the term's letters and digits in another
    form.
  - `LOCAL_VOICE_VOCAB_LISTS=<file>` runs it with other lists, one per line, for S2's real captures.
- **Machine.** Windows 11, RTX 5070 Laptop GPU over Vulkan (`Vulkan1`; the Radeon iGPU was not used).
  A decode took 193 ms at the median (debug build). Kokoro and the corpus sampling ran at below-normal
  priority.

### Deviations from the spec

- **Over-correction corpus.** Tatoeba only; the spec's "plus history transcripts" is dropped. History
  keeps 5 entries, too few to matter (brief).
- **Harness location.** `src-tauri/src/vocabulary/bench.rs`, not `examples/bench_vocab.rs` (brief).
- **A fourth threshold.** `max_spelling_distance_near_key` was added in iteration 3; see below.

## Earlier runs (tune and gate halves)

The rest of this page is the history before fix round 1. Its gate-half table was S1's record until
the holdout ran:

| S1 gate (gate half, run G2, before fix round 1) | Bar                 | Value                                         | Pass |
| ----------------------------------------------- | ------------------- | --------------------------------------------- | ---- |
| English term recall                             | at least 85%        | 25/31 = 80.6% (Wilson 95%: 63.7–90.8)         | no   |
| Spanish term recall, homophones excluded        | at least 70%        | 18/24 = 75.0% (55.1–88.0); homophones 0/2     | yes  |
| Wrong insertions, neutral and control clips     | 0                   | 1 (`digits_09`, from the boost)               | no   |
| Over-correction corpus                          | at most 1 per 2,000 | 4 in 10,000 = 0.80 per 2,000                  | yes  |
| Non-term WER against no list                    | at most +0.5 points | 2.91% vs 2.55% = +0.36 (English alone: +0.57) | yes  |
| Corrector time, p95                             | at most 2 ms        | 0.30 ms at 100 terms, release (below)         | yes  |
| Wrong insertions at 200 terms                   | 0, or cap stays 100 | 1 (the same clip): **the cap stays 100**      | -    |

The gate half is not a clean holdout any more: three corrector fixes in iteration 4 came from the gate
half's printed failures, as the procedure allows (see [Iterations](#iterations)). Gate run 1, before
them, scored lower on every recall gate.

### Iterations

All runs used the same cached decodes; only the corrector changed. Tune numbers are at 100 terms, boost
plus corrector, with the parameters in force at the time.

| #   | Half | Change before the run                                      | EN recall   | ES recall (no homophones) | Insertions | Corpus per 2,000 |
| --- | ---- | ---------------------------------------------------------- | ----------- | ------------------------- | ---------- | ---------------- |
| 1   | tune | none (Task 3 corrector, k1/s0.50)                          | 29/35 82.9% | 19/24 79.2%               | 1          | not run          |
| 2   | tune | numbers must agree; a term part splits at a digit          | 29/35 82.9% | 19/24 79.2%               | 0          | 3.80 (fail)      |
| 3   | tune | a key one edit away needs spelling at most 0.4             | 28/35 80.0% | 19/24 79.2%               | 0          | 1.00             |
| G1  | gate | thresholds frozen                                          | 24/31 77.4% | 16/24 66.7%               | 2          | 0.80             |
| 4   | tune | run-together common words; short keys; short onset (below) | 28/35 80.0% | 19/24 79.2%               | 0          | 1.00             |
| G2  | gate | none                                                       | 25/31 80.6% | 18/24 75.0%               | 1          | 0.80             |

Each fix has a unit test in `correct.rs`.

1. **Numbers must agree** (`numbers_with_letters_must_agree`).
   - **Seen in iteration 1.** The boost turned "GPT-5" into "GPT-4". The phonetic rule then completed
     it to the listed GPT-4o: same digits and same key.
   - **Fix.** Spans are now compared on their numbers: each digit run with the letters right after
     it ("4o", "2b", "5070"). Before, only the digits were compared.
2. **A term part splits where letters meet digits** (`a_term_part_splits_where_letters_meet_digits`).
   - **The regression.** Task 3 left "Qwen 3" uncorrected with Qwen3 listed: one term part met two
     tokens.
   - **Fix.** Alignment may now split one part at a letter/digit boundary, unless the letter side is
     a common word. So "a 4" is still never A4. No fixture clip produced "Qwen 3": Parakeet wrote
     "QN3", which the phonetic rule fixes.
3. **A key one edit away needs a closer spelling** (`a_key_one_edit_away_needs_a_closer_spelling`).
   - **Seen in iteration 2.** With the tune list, the corpus had 19 false changes in 10,000 sentences,
     14 of them Spanish. They were uncommon inflected words one Double Metaphone edit from a listed
     name, at spelling distances of 0.44 to 0.50: "mantuve" to Quantivo, "faltara" to Malhotra,
     "derriten" to Veridyn.
   - **The split.** The tune half's true corrections with a key one edit away were all at 0.43 or
     below, and all but one at 0.40 or below. Its false changes were at 0.38 to 0.50.
   - **Fix.** A new parameter, `max_spelling_distance_near_key`, set to 0.40, swept in {0.34, 0.40,
     0.45}.
4. Iteration 4 had three fixes, all from gate-run-1 failures:
   - **Two common words run together count as ordinary for the phonetic rule**
     (`two_common_words_run_together_are_common`). Gate run 1 had "super base" written "Superbase",
     then corrected to Supabase. A token that is two common words of 4 or more letters is now
     ordinary. The same-letters rule still treats it as a name, so "brightloom" still becomes
     Brightloom.
     - **The trade.** The gate clip that says "Supabase" is also written "Superbase", so that hit was
       lost. The transcript is identical in both cases, and the spec puts zero insertions first.
   - **A three-letter key may be one edit from a four-letter key**
     (`keys_one_edit_apart_may_be_short_on_one_side`). Before, both keys had to be at least 4
     letters long; now one is enough. It recovers "Angozi" (ANKS) for Ngozi (NKS) and "ICIAR" (ASR)
     for Itziar (ATSR).
   - **A short common onset may start a span** (`a_short_common_onset_joins_a_close_span`). A first
     word of at most 2 letters may start the span when the rest is not common and the whole is
     within 0.2 in spelling. It recovers "PR Zybilski" for Przybylski and "Su papase" for Supabase,
     and absorbs the "Tu" of "Tu Bizarreta" (tune half) into Zubizarreta.

I stopped after gate run 2. Every remaining English miss would need a looser gate than the corpus
allows, or cannot be reached by sound (see [Known misses](#known-misses-gate-half)). The remaining
insertion comes from the decoder, not the corrector.

### Threshold choice

| Grid point (k / min key / s / near) | Unit tests | Tune recall (all) | Tune insertions | Tune corpus per 2,000 |
| ----------------------------------- | ---------- | ----------------- | --------------- | --------------------- |
| k0, s 0.34 / 0.40                   | fail       | 40/59 67.8%       | 0               | 0.20 / 0.60           |
| k0, s 0.50 / 0.55                   | fail       | 41/59 69.5%       | 0               | 0.80                  |
| k1, s 0.34 / 0.40                   | fail       | 45–46/59          | 0               | 0.20–0.80             |
| k1, s 0.50, near 0.34               | pass       | 46/59 78.0%       | 0               | 0.80                  |
| **k1, s 0.50, near 0.40**           | **pass**   | **47/59 79.7%**   | **0**           | **1.00**              |
| k1, s 0.50, near 0.45               | pass       | 48/59 81.4%       | 0               | 2.20 (fail)           |
| k1, s 0.55, near 0.40               | pass       | 47/59 79.7%       | 0               | 1.00                  |
| k1, s 0.55, near 0.45               | pass       | 48/59 81.4%       | 0               | 2.20 (fail)           |

- **The candidates.** The Task 3 unit tests only pass with `max_key_distance_long` 1 and
  `max_spelling_distance` 0.5 or more. "QN" for Qwen is at 0.5, and "Pagnoni" and "Nubexa" need a key
  one edit away (`.bench/vocab/unit-sweep.txt`).
- **The choice.** Of those, the best tune recall with zero tune insertions and a tune corpus within the
  limit is k1/s0.50/near 0.40, tied with s0.55. The tie goes to the stricter 0.50.
- **The values.** `DEFAULT_PARAMS` is therefore `max_key_distance_long: 1`, `min_long_key: 4`,
  `max_spelling_distance: 0.5` and `max_spelling_distance_near_key: 0.4`. The first three are the Task 3
  values. `thresholds_are_the_benchmarked_ones` pins all four.
- **The margin.** The tune corpus sits exactly at the limit, 5 false changes in 10,000. English alone
  is at 1.20 per 2,000.

**Spike cases.**

- Every case in `fixes_spike_errors` passes.
- "Cifrex" for Zyphrex is out of reach, at spelling distance 0.57. It came up again here (gate clip
  `es_en_11`).
- "Alcira" for Halcyra would be fixed with Halcyra listed: one key edit, spelling 0.29. Against
  "Halcyra Health" the transcript is "Alcira Ealt" (tune clip `es_en_05`), which is too far.
- "Tag" for Tadhg and "Xavier" for Xabier stay as they are by design.

### Results (gate half, run G2)

Thresholds k1/m4/s0.50/n0.40. Insertions are counted in neutral and control clips; no other clip had
one. WER is non-term.

| Configuration   | Size   | EN recall   | ES recall (no homophones) | Insertions | WER   | Repaired | Damaged |
| --------------- | ------ | ----------- | ------------------------- | ---------- | ----- | -------- | ------- |
| none            | any    | 13/31 41.9% | 7/24 29.2%                | 0          | 2.55% | -        | -       |
| boost           | 25–200 | 18/31 58.1% | 9/24 37.5%                | 1          | 2.91% | 8        | 2       |
| correct         | 25–200 | 24/31 77.4% | 18/24 75.0%               | 0          | 2.55% | 20       | 0       |
| boost + correct | 25–200 | 25/31 80.6% | 18/24 75.0%               | 1          | 2.91% | 21       | 2       |

- **List size.** The boost's output was identical at 25, 50, 100 and 200 terms for every clip, in both
  halves; the distractors never changed a decode. Recall and insertions are therefore flat across
  sizes, and only corrector time grows.
- **Corrector alone.** It has no insertion and no WER cost. The boost adds one English hit (RTX 5070
  from "RTX fifty seventy"), one insertion (RTX 5080 to 5070) and one damaged word ("Zyphra" pulled
  to "Zyphre").

Tune half, same thresholds (run 4):

| Configuration   | EN recall   | ES recall   | Insertions | WER   |
| --------------- | ----------- | ----------- | ---------- | ----- |
| none            | 10/35 28.6% | 6/24 25.0%  | 0          | 3.12% |
| boost           | 21/35 60.0% | 8/24 33.3%  | 0          | 3.12% |
| correct         | 24/35 68.6% | 17/24 70.8% | 0          | 3.12% |
| boost + correct | 28/35 80.0% | 19/24 79.2% | 0          | 3.12% |

Recall by how the unboosted decode heard the term (gate half, 100 terms, both languages):

| Configuration   | First-sound error | Common-word collision | Neither     | Homophone terms |
| --------------- | ----------------- | --------------------- | ----------- | --------------- |
| none            | 0/26 0%           | 0/8 0%                | 20/28 71.4% | 0/2             |
| boost           | 2/26 7.7%         | 1/8 12.5%             | 24/28 85.7% | 0/2             |
| boost + correct | 15/26 57.7%       | 4/8 50.0%             | 27/28 96.4% | 0/2             |

The boost alone almost never fixes a first-sound error, as the spike found. The corrector brings
those to 58%.

#### Corrector time

Release build (`cargo test --release --lib vocabulary::bench:: -- --ignored`, gate half, cached
decodes). It gave the same recall, insertions and corpus counts as the debug runs.

| What is timed, p95                                 | 25 terms | 50 terms | 100 terms | 200 terms |
| -------------------------------------------------- | -------- | -------- | --------- | --------- |
| `Corrector::new` plus `apply`, per clip            | 0.09 ms  | 0.16 ms  | 0.30 ms   | 0.55 ms   |
| `apply` per corpus sentence (corrector built once) | -        | -        | 0.07 ms   | -         |

The debug build is about 12 times slower (3.7 ms per clip at 100 terms).

#### Known misses (gate half)

- **English, 6 misses.**
  - Kowalczyk, twice: written "Kawksic" and "Kawalksic", too far in spelling.
  - Achterberg: "Ed Sterberg". The onset is short and common, but at 0.3 the spelling is not close
    enough.
  - Byrne-Donoghue: "buy-in Donacy".
  - kubectl: "Cube Control", spoken "kube control". It cannot be reached by sound.
  - Supabase: "Superbase", the deliberate trade above.
- **Spanish, 6 misses.**
  - Txema, 3 times: written "Chema", the Castilian spelling of the same name, and a common word. It
    behaves like a homophone but was not marked as one before the runs, so it counts.
  - Goikoetxea, twice: "Koiku Etshea" and "Goicó Echea".
  - Zyphrex: "Cifrex".
  - The homophone term Xabier came out as "Xavier" twice; it is excluded and reported.
- **Insertion.** `digits_09`: the boost turned "RTX 5080" into "RTX 5070". In the tune half it turned
  "GPT-5" into "GPT-4". That one stays uncorrected now, so it costs WER, not an insertion.
  - **The pattern.** The boost pulls nearby numbers toward a listed model name.
  - **Options.** Dropping terms with digits from the boost list would avoid it; the corrector's
    same-letters rule would still spell them. The cost is the one hit the boost gave (RTX 5070 from
    "RTX fifty seventy"). That is a decoder-list decision (Task 4), not a corrector fix. Fix round 1
    made it: terms with digits no longer go to the boost.

## Full pipeline (spec 7.4)

`vocabulary_pipeline_on_device` takes the 47 gate-half clips that say a term, boost plus corrector at
100 terms. It sends them through the real cleanup server (Qwen3-4B-Instruct-2507, llama.cpp b12927 on
the RTX 5070) and then `second_pass`.

- All 47 were cleaned.
- 43 of 43 terms present before cleanup were present after it.
- Cleanup changed no term.

**Holdout (fix round 1),** with `LOCAL_VOICE_VOCAB_HALF=holdout`: 89 clips.

- 88 were cleaned. For `hold_term_en_34` ("Lower max_tokens so the replies stay short"), cleanup's
  own check rejected the model's reply as not a cleanup, so the corrected transcript was kept as it
  was.
- 82 of 82 terms were kept after cleanup and the second pass.

## Allowed characters (spec 5.1)

- **The test.** `allowed_chars_tokenize_on_device` boosts `a<letter>b` for every non-ASCII letter
  `normalize_term` allowed, and watches for Parakeet's "has characters the model cannot write" warning.
- **The removed letters.** 64 of 190 failed and were removed from the allowed set, in `UNWRITABLE` in
  `terms.rs` and `myWords.ts`. Among them are uppercase Ñ (U+00D1; lowercase ñ is fine), Ë, Ï, Ò, Ù,
  Û, ð, þ, ÿ, the Turkish ğ, ı, İ and ş, Ĳ, Ŀ, ŉ and ſ.
- **The rerun.** All 126 letters left pass.
- **Underscore.** Of the allowed ASCII punctuation, `_` cannot be written either. Every snake*case
  term (`bench_stt`, `serde_json`) is skipped by the decoder, which logs a warning that quotes the
  term. It is kept valid because the corrector's same-letters rule still spells "bench stt" as
  `bench_stt`. Spec section 6 says terms are never logged, so since fix round 1
  `active::boost_terms` keeps terms with `*` from the decoder, and the engine never sees or logs
  them.

## Caveats

- **Synthetic speech.** Every clip is Kokoro speech, one voice per clip, with no noise, no accent
  variety beyond six voices and no hesitations. Real-voice clips (spec 7.5) are still to come. Kokoro
  mispronounces some names in its own way: Polish names, Basque "tx", "Tadhg".
- **Small samples.** The holdout has about 50 term occurrences per language, so a Wilson interval
  spans about ±12 points. Spanish passes by one occurrence (33/47; 32/47 would be 68.1%). The old
  halves have about 30 per language and half; a Wilson interval spans about
  ±13 to ±18 points. The gates read the point estimates, as the spec says.
- **Debug build.** Recall, insertions and WER do not depend on the build. Only the timing does, and it
  is measured in release above.

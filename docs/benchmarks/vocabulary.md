# Custom vocabulary benchmark (S1 to S4)

## Summary

Every number here is from synthetic speech (Kokoro), measured on the RTX 5070. Real voices (spec 7.5) are not measured yet, and that is the evidence that decides S1.

| Stage                         | Result                                                                                                                                                                                                                                                                                                                                                            |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| S1: boost and corrector       | **NOT MET** on the synthetic holdout2. English recall 78.8% (bar 85%), Spanish 61.7% (bar 70%), 5 wrong insertions (bar 0), non-term WER +0.54 (bar +0.5). Corpus and speed pass. The bars were not moved.                                                                                                                                                        |
| S2: screen capture            | **Partly measured.** Capture time is under 150 ms (p95) where measured (Chrome, Cursor, test windows); the synthetic page passes (6 of 6 names, 5 junk); stress tests pass. Real-page junk rate, the corpus with real lists, the time in seven apps (Edge, VS Code, Notepad, Explorer, Word, Slack, Discord) and a clean Chrome memory figure wait for the owner. |
| S3: recently seen             | **Met.** A name seen on one page is still spelled right on another; expiry and clearing pass with an injected clock.                                                                                                                                                                                                                                              |
| S4: learned and blocked words | **Strict replay NOT MET:** 1 of 127 clips taught a word (a boost insertion), where the gate says none. The rule tests, the block list, the remove-versus-learn race and the over-correction run with 200 learned words pass.                                                                                                                                      |

What follows the summary is the full record: S1 first, then S2 and S4, then [what is still pending](#still-pending-needs-the-owner).

Screen capture's results (S2) are in [Screen capture (S2)](#screen-capture-s2); learning's replay (S4) is in [S4 learning replay](#s4-learning-replay); recently seen (S3) and the run through the real binary are in [S3 recently seen](#s3-recently-seen) and [End to end through the real binary](#end-to-end-through-the-real-binary-task-13).

Goal: decide whether the decoder boost (transcribe-cpp's Parakeet phrase boost) plus the corrector
(`src-tauri/src/vocabulary/correct.rs`) spell listed names right without touching ordinary words, and
choose the corrector's thresholds. The gates are spec section 7.6 (S1), applied verbatim at 100 terms.

**S1 is NOT MET.** On the synthetic holdout2, at the spec's bars, four of the six gates fail. The spec
values stay as they are. Tuning has stopped (fix round 3): what follows is measured, not tuned. The
record is holdout2, run once with frozen thresholds and the known-word guard, in the shipping
configuration (boost plus corrector, chosen on dev data).

- **Two gates pass:** the over-correction corpus (0 false changes in 10,000 sentences) and corrector
  time (0.25 ms p95).
- **Four fail:**
  - English recall, 78.8% (bar 85%);
  - Spanish recall, 61.7% (bar 70%);
  - wrong insertions, 5 (bar 0);
  - non-term WER, +0.54 points (bar +0.5).
- **Corrector only** fails English recall, Spanish recall and insertions (3), and passes WER.
- **The cap stays 100:** the 200-term check has the same insertions.
- **Speech is synthetic (Kokoro).** Holdout2's Basque names were heard worse than earlier halves'; see
  [Holdout2 misses](#holdout2-misses).

## Where S1 stands (fix round 3)

**The net gain is large.** On holdout2, from no list to boost plus corrector:

| Measure              | No list     | Boost + corrector | Change       |
| -------------------- | ----------- | ----------------- | ------------ |
| English recall       | 14/52 26.9% | 41/52 78.8%       | +51.9 points |
| Spanish recall       | 12/47 25.5% | 29/47 61.7%       | +36.2 points |
| Corpus false changes | -           | 0 in 10,000       | -            |

The other halves show the same jump. On holdout 1, English went from 30.8% to 88.5% and Spanish from
34.0% to 70.2%. On dev, English went from 34.8% to 78.8% (23/66 to 52/66).

**The two holdouts disagree by more than the gates' margins.** Both were built the same way, by the
same rules and in the same proportions. The corrector and its thresholds were the same, except for the
guard.

| Gate                | Holdout 1 (fix round 1) | Holdout2 (fix round 2) |
| ------------------- | ----------------------- | ---------------------- |
| English recall      | 88.5% (77.0–94.6)       | 78.8% (66.0–87.8)      |
| Spanish recall      | 70.2% (56.0–81.3)       | 61.7% (47.4–74.2)      |
| Insertions          | 5                       | 5                      |
| Non-term WER change | −0.11                   | +0.54                  |

- **The size of the swing.** English moved about 10 points. With about 50 occurrences per language, a
  Wilson interval is ±11 to ±14 points wide. The bars sit inside both intervals, so one synthetic
  holdout cannot tell pass from fail.
- **What drives it.** Most of the swing is which names the decoder happens to hear as other words:
  holdout2's Basque names came out as "Aisea", "Hirache" and "del aire". It is not the corrector.

**Miss classes**, both holdouts:

1. **Heard as another real word or name.** Ferencz as "Pharynx", Leire as "del aire", Jokin as
   "Hawking", Kustomize as "Customize". A sound rule must leave real words alone, so these are out of
   reach by design.
2. **Identifiers split or dotted.** "type sense", "Maile Search", "gitElement by id", ".env",
   "a sync.io", "Rust Up". These are out of reach of a spelling-distance match.
3. **Too far in spelling.** "Usuazan" for Oosthuizen, "Rottenbach", "Cifrex". Past the 0.5 bound,
   which the corpus does not allow loosening.
4. **Homophones.** "Hirache", "Echanis", "Ochoa", "Arancha". Identical sound, so the spelling cannot
   be recovered by sound.
5. **Real-name spellings kept by the guard.** "Aymar", "Aramburu". This is the guard's known cost.

**Remaining insertion classes**, on holdout2:

1. **The short-onset rule on a real place.** "La Chepelle" became Lachapelle.
2. **A real word under the guard's floor.** "pellucid" (Zipf 1.6) became Pellucio.
3. **A near-name non-word.** "Pernat" (said "Bernat") became Beñat.
4. **Boost-started.** The boost pulled "Marjanac" to "Marjanak" and "Oosterhuis" to "Oosthuiz", and
   the corrector finished them as Marjanovic and Oosthuizen. Only boost plus corrector has these.
5. **By design.** "session storage" became sessionStorage, the ruled My-words behavior. Reported, not
   gated.

**End to end (fix round 3).** `vocabulary_pipeline_on_device` ran once on holdout2: all 149 clips
(fix round 2's run took only the 89 that say a term), cached decodes, boost plus corrector at 100
terms, then the real cleanup server (Qwen3-4B-Instruct-2507) and the second pass. This is what the
user gets.

| Stage                         | EN recall   | ES recall (no homophones) | Insertions | By design | Non-term WER |
| ----------------------------- | ----------- | ------------------------- | ---------- | --------- | ------------ |
| After the first correction    | 41/52 78.8% | 29/47 61.7%               | 5          | 1         | 3.91%        |
| After cleanup and second pass | 41/52 78.8% | 29/47 61.7%               | 5          | 1         | 4.02%        |

- **Cleanup ran on all 149 clips.** It recovered no term, lost no term (79 of 79 kept) and inserted no
  listed term.
- **One word.** Outside the terms, cleanup broke one reference word and fixed none, so non-term WER
  rises by 0.11 points.
- **No glossary.** Cleanup gets no list of the user's words. Spec 5 leaves "vocabulary candidates for
  the cleanup LLM" out unless the evaluation shows errors the corrector cannot fix. These numbers show
  that cleanup, as it is, neither helps nor hurts the terms. Giving it the list was measured later
  and recovered nothing while inserting terms: see
  [Cleanup with the word list](#cleanup-with-the-word-list-issue-8-not-shipped).

**Word lists warm at startup.** The common lists and the known-word lexicon are parsed on first use.
In a release build that first use costs about 4 ms for each common list (29,979 English and 28,787
Spanish words) and 17 to 19 ms for the 109,051 known words, three runs (`word_list_parse_cost`). A
background thread parses them when the app starts (`vocabulary::warm_up_in_background`), so no
dictation pays it.

**Remedies, none of them threshold changes:**

- **Real-voice clips (spec 7.5).** Real speakers, accents and noise, to measure S1 on what users say
  rather than on Kokoro's renderings. Two synthetic holdouts already disagree by more than the
  margins.
- **Blocked words and learned words (S4).** A user can block a term that keeps being inserted
  ("Lachapelle" in a text about Paris). Learned words carry the user's own spellings.
- **Learning from the user's edits (follow-up).** Aliases, such as "Pharynx" → Ferencz,
  "type sense" → Typesense and "Hirache" → Iratxe, learned when the user corrects a transcript. This
  is the remedy for miss classes 1, 2 and 4, which no sound rule can reach without insertions.

### S1 gates on holdout2

| S1 gate (holdout2, 100 terms)            | Bar                 | Boost + corrector (shipping)            | Pass | Corrector only                      | Pass |
| ---------------------------------------- | ------------------- | --------------------------------------- | ---- | ----------------------------------- | ---- |
| English term recall                      | at least 85%        | 41/52 = 78.8% (66.0–87.8)               | no   | 37/52 = 71.2% (57.7–81.7)           | no   |
| Spanish term recall, homophones excluded | at least 70%        | 29/47 = 61.7% (47.4–74.2); hom. 2/6     | no   | 25/47 = 53.2% (39.2–66.7); hom. 2/6 | no   |
| Wrong insertions, neutral and control    | 0                   | 5                                       | no   | 3                                   | no   |
| By design (My-word compound)             | reported, not gated | 1 ("session storage" as sessionStorage) | -    | 1                                   | -    |
| Over-correction corpus                   | at most 1 per 2,000 | 0 in 10,000 = 0.00                      | yes  | 0.00 (corrector only either way)    | yes  |
| Non-term WER against no list             | at most +0.5 points | 3.91% vs 3.37% = +0.54                  | no   | 3.80% vs 3.37% = +0.43              | yes  |
| Corrector time, p95 (release)            | at most 2 ms        | 0.25 ms at 100 terms, 0.45 ms at 200    | yes  | 0.26 ms                             | yes  |
| Wrong insertions at 200 terms            | 0, or cap stays 100 | 5: **the cap stays 100**                | -    | 3                                   | -    |

Wilson 95% intervals are in brackets.

**How the record was made (fix round 2).**

1. **The known-word guard.** The first holdout's insertions were mostly real words the decoder had
   written right ("Vukovar", "Kierkegaard", "Dagenham"). Now the phonetic rule never respells a span
   the decoder wrote as real words; see [Known-word guard](#known-word-guard-fix-round-2). The floor
   and length were chosen on dev data, the tune and gate halves; the holdout was not consulted.
2. **The configuration.** It was chosen on dev data before holdout2 ran: boost plus corrector.
3. **Holdout2.** It has 55 new terms and 149 clips in the first holdout's harder style, homophones
   marked before the run, and it ran once.

The first holdout (fix round 1) and the tune and gate runs below are kept as history.

## Known-word guard (fix round 2)

**The rule.** A span is guarded when every token in it is an ordinary or a known word, and at least
one token is known.

- A token is known when two things hold:
  - its folded letters are in `src-tauri/resources/known_words.txt` with a Zipf frequency of at
    least `min_known_zipf`;
  - it has at least `min_known_letters` letters and no digits.
- Short tokens like "QN" and "quen" are list noise, so they stay correctable.
- The same-letters rule is unchanged.

**The lexicon.** `scripts/make_known_words.py` writes it from wordfreq 3.1.1 (CC-BY-SA 4.0, in
`THIRD_PARTY_NOTICES.md`).

- **Contents:** the English and Spanish words that are not in the 30,000-word common lists, with Zipf
  of at least 2.0 (the higher of the two languages) and at least 5 letters.
- **Format:** grouped by Zipf in tenths, so the floor can be raised without regenerating.
- **Size:** 109,051 words, 1.04 MB, embedded and parsed once on first use.

**The choice, on dev data** (tune and gate halves, 100 terms, boost plus corrector):

| Guard               | EN recall   | ES recall    | Insertions (100 / 200) | Corpus per 2,000 (dev list) |
| ------------------- | ----------- | ------------ | ---------------------- | --------------------------- |
| off                 | 52/66 78.8% | 37/48 77.1%  | 0 / 0                  | 1.00                        |
| Zipf 1.5, 4 letters | 50/66       | 35/48        | 0 / 0                  | 0.00                        |
| Zipf 1.5, 5         | 50/66       | 36/48        | 0 / 0                  | 0.20                        |
| Zipf 1.5, 6         | 51/66       | 37/48        | 0 / 0                  | 0.60                        |
| Zipf 2.0, 4         | 52/66       | 36/48        | 0 / 0                  | 0.20                        |
| **Zipf 2.0, 5**     | **52/66**   | **37/48**    | **0 / 0**              | **0.20**                    |
| Zipf 2.0, 6         | 52/66       | 37/48        | 0 / 0                  | 0.60                        |
| Zipf 2.5, 4 / 5 / 6 | 52/66       | 36 / 37 / 37 | 0 / 0                  | 0.40 / 0.40 / 0.80          |
| Zipf 3.0, any       | 52/66       | 37/48        | 0 / 0                  | 1.00                        |

- **The choice.** Dev has no wrong insertion at any point, so the choice rests on recall and the
  corpus. Zipf 2.0 with 5 letters keeps every hit the unguarded corrector had, and cuts the dev
  corpus from 1.00 to 0.20.
- **Tests.** Every existing unit test passes, and so does `known_words_are_not_respelled`: Vukovar
  stays with Vukovic listed, ganáis and digáis stay with Dagenais listed, and "QN" still becomes
  Qwen. `thresholds_are_the_benchmarked_ones` pins the values.

**Configuration, on dev data** (Zipf 2.0, 5 letters, 100 terms):

| Config            | EN recall   | ES recall   | Insertions (100 / 200) | Non-term WER change |
| ----------------- | ----------- | ----------- | ---------------------- | ------------------- |
| boost + corrector | 52/66 78.8% | 37/48 77.1% | 0 / 0                  | 0.00                |
| corrector only    | 48/66 72.7% | 35/48 72.9% | 0 / 0                  | 0.00                |

- **The rule.** Insertions come first, then recall.
- **Dev data.** Both configurations have zero insertions there, so recall decides it, and boost plus
  corrector stays.
- **Holdout1 disagrees.** Its boost had made two of its five insertions. Dev was the only data allowed
  for the choice, so that evidence did not decide it; it is noted here, and the ruling on `active.rs`
  is the controller's.

## Holdout2 (S1's record)

- **Terms:** 55, none in an earlier half and none a distractor.
  - 12 names: Polish, Nigerian, South African, Québécois, Serbian, Dutch, Afrikaans, Irish, Hungarian
    and Icelandic.
  - 8 invented startups.
  - 7 real products: Kubeflow, Mosquitto, Typesense, Meilisearch, Logstash, Zigbee and ArgoCD.
  - 5 with digits: Raspberry Pi 5, Core i7, Quest 3, Tesla T4 and Snapdragon 8.
  - 7 code identifiers, `sessionStorage` and `max_retries` among them.
  - 16 Basque names.
- **Homophones:** Kepa ("quepa"), Iratxe (Irache) and Etxaniz (Echániz), marked before the run, with
  their three near clips.
- **Clips:** 149, in the same classes and proportions as the first holdout. The near collisions are
  real names and words: "La Chapelle", "Fitzgerald", "Vermeer", "Olajuwon", "Ferenc", "zephyr",
  "Talavera", "Mirabel", "pellucid", "mosquito", "Brezhnev", "Irache", "Zabala", "Uribe", "Lérida",
  "Bernat".
- **The run:** release build, RTX 5070, one run.

| Configuration   | EN recall   | ES recall (no homophones) | Insertions | Non-term WER |
| --------------- | ----------- | ------------------------- | ---------- | ------------ |
| none            | 14/52 26.9% | 12/47 25.5%               | 0          | 3.37%        |
| boost           | 30/52 57.7% | 16/47 34.0%               | 0          | 3.48%        |
| correct         | 37/52 71.2% | 25/47 53.2%               | 3          | 3.80%        |
| boost + correct | 41/52 78.8% | 29/47 61.7%               | 5          | 3.91%        |

By error type (boost plus corrector):

| Error type            | Hits        |
| --------------------- | ----------- |
| First-sound error     | 23/54 42.6% |
| Common-word collision | 12/18 66.7% |
| Neither               | 47/49 95.9% |

### Holdout2 insertions

| Clip         | Said                 | Unboosted    | Boosted     | Output     | Made by                                             | Configs           |
| ------------ | -------------------- | ------------ | ----------- | ---------- | --------------------------------------------------- | ----------------- |
| `h2_near_01` | "La Chapelle is"     | La Chepelle  | La Chepelle | Lachapelle | corrector, short onset ("La")                       | both              |
| `h2_near_10` | "The pellucid water" | pellucid     | pellucid    | Pellucio   | corrector ("pellucid" is Zipf 1.6, under the floor) | both              |
| `h2_near_23` | "Bernat trajo"       | Pernat       | Pernat      | Beñat      | corrector, phonetic                                 | both              |
| `h2_rare_06` | "Marjanac reviewed"  | Marginac     | Marjanak    | Marjanovic | boost, then corrector                               | boost + corrector |
| `h2_rare_08` | "Oosterhuis fixed"   | Oosterhewies | Oosthuiz    | Oosthuizen | boost, then corrector                               | boost + corrector |

- **By design.** "We need more session storage" became sessionStorage, the ruled My-words behavior.
- **A term clip, not gated.** "Brzezinski" was heard as "PR. Cesinski" and corrected to the
  distractor Zielinski.
- **What the guard changed.** The bench prints every grid point; I read the guard's effect after the
  run and chose nothing on it.
  - With the guard off, boost plus corrector would have had 8 insertions instead of 5, and Spanish
    recall would have been 68.1% instead of 61.7%.
  - The guard blocked real-name spellings of the Basque terms: "Aymar" (Zipf 2.2 in Spanish) for
    Aimar, and "Aramburu" (2.8) for Aranburu.

### Holdout2 misses

- **English, 11.**
  - Respelled as a common word or real name: Ferencz ×2 as "Pharynx", Oosthuizen as "Usuazan", and
    Nwosu as "Enwasu".
  - Split or dotted identifiers the sound cannot rejoin: "type sense", "Maile Search" ×2,
    "gitElement by id", ".env".
  - Kubeflow as "Cubaflow".
  - Hallgrimsson as "Hall Grimson".
- **Spanish, 18 without homophones.**
  - Basque names heard as other spellings: Haizea ×2 ("Aisea"), Ekaitz ("Kaites"), Aimar ×2
    ("Aymar", a real name the guard keeps), Aranburu ×2 ("Ramburu", "Aramburu"), Leire ("del aire"),
    Irati ("Irazi").
  - English terms in Spanish sentences: Zephrel, Kubeflow, Logstash, Zigbee, Brzezinski, Olaniyan,
    Hallgrimsson, sessionStorage ("sesión storaje") and pytest ("pie test").
- **Homophones, 4 of 6 missed:** Iratxe ×2 as "Hirache", and Etxaniz as "Chanis" and "Echanis".
- **Full pipeline on holdout2, fix round 2** (the 89 clips that say a term, the older pipeline
  test): 89 of 89 clips were cleaned, and 73 of 73 terms were kept after cleanup and the second pass.
  The fix round 3 end-to-end run took all 149 clips and kept 79 of 79 terms (see
  [Where S1 stands](#where-s1-stands-fix-round-3)).

## Holdout 1 (fix round 1; history)

This was S1's record after fix round 1, before the known-word guard. Its insertions, real words
the decoder had written right, motivated the guard. The holdout is used up now, and it was not
consulted when the guard's thresholds were chosen.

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
2. **A fresh holdout was built.** It has 55 new terms and 149 clips (see [Holdout 1 fixtures](#holdout-1-fixtures)),
   and its homophones were marked before the run.
3. **It ran once,** with the thresholds frozen since iteration 4. Nothing in the corrector changed
   after it.

### Holdout 1 fixtures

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

### Holdout 1 results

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

### Holdout 1 insertions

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

### Holdout 1 misses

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
    In a neutral clip, a listed term that the unboosted decode already wrote is never counted, so the
    metric undercounts the wrong terms a user sees.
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
  - `overcorrection_on_device` runs the corrector over both files with a 100-term list, seed 7. The
    list is the terms of the half in `LOCAL_VOICE_VOCAB_HALF` (gate by default), filled with
    distractors.
  - The tuning runs used the tune half and the old gate the gate half. The guard's choice used dev.
    Each holdout run used that holdout's terms plus distractors.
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

**Corrector rules beyond spec 5.7.** The spec's revision 4 now describes them. Each has a unit test
in `correct.rs`, and no threshold was chosen on a holdout.

- **Numbers with their letters** (`numbers_with_letters_must_agree`).
  - **Spec:** digits must be equal.
  - **Now:** each digit run is compared together with the letters right after it ("4o", "2b",
    "5070").
  - **Reason:** the boost wrote "GPT-4" for "GPT-5", and the phonetic rule completed it to the listed
    GPT-4o.
  - **Data:** tune half, iteration 1 (iteration 2 in [Iterations](#iterations)).
- **Two common words run together count as ordinary** (`two_common_words_run_together_are_common`).
  - **Spec:** only common words block a span's ends.
  - **Now:** so does a token that is two common words of 4 or more letters each.
  - **Reason:** "super base" was written "Superbase" and then corrected to Supabase, a wrong
    insertion.
  - **Data:** gate run 1 failures, checked on the tune half (iteration 4).
- **One long key is enough** (`keys_one_edit_apart_may_be_short_on_one_side`).
  - **Spec:** a key edit distance of 1 needs keys of 4 or more characters, which was read as both
    keys.
  - **Now:** one key of 4 or more is enough.
  - **Reason:** it recovers "Angozi" (ANKS) for Ngozi (NKS) and "ICIAR" (ASR) for Itziar (ATSR).
  - **Data:** gate run 1 failures, checked on the tune half (iteration 4).
  - **Re-evaluate on real voices (spec 7.5):** it loosens the key gate.
- **A short common onset may start a span** (`a_short_common_onset_joins_a_close_span`).
  - **Spec:** a phonetic span never starts with a common word.
  - **Now:** a 2- or 3-word span may start with a common word of at most 2 letters, when the rest is
    not common and the whole span is within 0.2 in spelling.
  - **Reason:** it recovers "PR Zybilski" for Przybylski and "Su papase" for Supabase.
  - **Data:** gate run 1 failures and the tune half's "Tu Bizarreta" (iteration 4).
  - **Re-evaluate on real voices (spec 7.5):** it caused the holdout2 insertion "La Chepelle" →
    Lachapelle. Removing it because of that would be tuning on the record, so it stays until real
    voices measure it.
- **The known-word guard** (`known_words_are_not_respelled`).
  - **Spec:** not in it.
  - **Now:** a span the decoder wrote as real words is never respelled by sound. The thresholds are
    `min_known_zipf` 2.0 and `min_known_letters` 5.
  - **Reason:** it cuts real-word respellings: the dev corpus fell from 1.00 to 0.20 per 2,000 with
    no lost hit.
  - **Data:** dev (tune plus gate halves), fix round 2; see [Known-word guard](#known-word-guard-fix-round-2).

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

### Cleanup with the word list (issue #8): not shipped

Cleanup never sees the user's words, so it recovers no term the corrector missed ("type sense" for
Typesense). The experiment gave it the clip's 100-term list and measured what that buys. **It recovered
no term on either half, wrote listed terms where nobody said them, and nearly doubled cleanup time, so
cleanup still gets no list.**

Method, 2026-12-23: `vocabulary_pipeline_on_device` on all clips of a half, boost plus corrector at 100
terms, then the real cleanup server (Qwen3-4B-Instruct-2507, llama.cpp b12927, RTX 5070) and
`second_pass`. The list was appended after the benchmarked prompt, so the server's prompt cache still
held the fixed part:

```text
The speaker's own terms, spelled the way they want them: <term>; <term>; ...
Exception to rule 5: when a word or phrase in the transcript is a misheard form of one of these terms
(it sounds like it and the term fits the sentence), write the term exactly as listed. Never add a term
the speaker didn't say.
```

Variant B1 kept `repair` as it ships. Variant B2 also let `repair` keep any changed stretch made only of
listed words, in case `repair` was putting recoveries back. The prompt was written on the dev half
(tune plus gate) and run once on holdout2.

| Half (clips)   | Variant | Terms recovered | Listed terms inserted | Non-term words broken | Cleanup ms p50 / p95 |
| -------------- | ------- | --------------- | --------------------- | --------------------- | -------------------- |
| dev (160)      | no list | 0               | 0                     | 0                     | 134 / 186            |
| dev (160)      | B1 list | 0               | 3                     | 0                     | 268 / 316            |
| dev (160)      | B2 list | 0               | 3                     | 0                     | 266 / 318            |
| holdout2 (149) | no list | 0               | 0                     | 0                     | 143 / 181            |
| holdout2 (149) | B2 list | 0               | 1                     | 1                     | 259 / 301            |

- **Misses before cleanup:** dev 14 English and 10 Spanish, holdout2 10 and 18. None came back.
- **Insertions** are all the corrector's hard case, a name that sounds like a listed one: "Oyelowa" as
  Oyelaran, "Zyphre" as Zyphrex, "Lumivia" as Lumivex, and "handy tools" as "Handy tools".
- **Time:** the list costs about 120 ms per dictation, all of it prompt processing.

The remedy for these misses stays the one above: learning aliases from the user's edits (issue #4). A
larger cleanup model could be measured the same way: the variant is the text above appended to the
system prompt in `cleanup::dictation::request`, with the clip's list passed from the bench.

## Live preview (issue #6)

The live preview showed the decoder's text, so a name looked wrong while it was spoken and was fixed
only at the paste. It now goes through the corrector with the dictation's list, read when the preview
first shows text. **On the dev half the last preview frame spells 91 of 116 said terms right (56
uncorrected), on holdout2 74 of 105 (48). Correction adds no flicker of its own: every term that
vanished from one frame to the next did so because the decoder's own words changed.**

Method, 2026-12-23: `preview_correction_on_device` (`managers/transcription/preview.rs`) feeds each
clip to the real `ChunkPreview::step` in 30 ms frames, on audio time, each tail decode counted as 100
ms (the measured p50 is 87 to 126 ms), so a tail is decoded every 500 ms of audio as in the app. The
decodes run on Parakeet with the boost at 100 terms. Each frame is scored as decoded and as
`PreviewCorrector` shows it, with the clip's list.

| Half (clips)   | Preview   | Frames | Solid revisions | Terms vanished | Said terms right at the end | Unsaid terms at the end | Frames with an unsaid term |
| -------------- | --------- | ------ | --------------- | -------------- | --------------------------- | ----------------------- | -------------------------- |
| dev (160)      | decoded   | 967    | 59              | 21             | 56/116                      | 0                       | 5                          |
| dev (160)      | corrected | 967    | 63              | 12             | 91/116                      | 0                       | 9                          |
| holdout2 (149) | decoded   | 847    | 50              | 24             | 48/105                      | 0                       | 10                         |
| holdout2 (149) | corrected | 847    | 53              | 23             | 74/105                      | 5                       | 24                         |

- **Solid revisions** are frames whose solid words don't begin with the last frame's. The decoder
  makes most of them. Correction made 6 per half, each the last solid word joining the next into a
  listed term ("use" becoming useQuery once "query" settled, "Tu" becoming Zubizarreta). The decoded
  preview shows "use" before "query" exists, so that change can only move, not go.
- **Unsaid terms at the end** on holdout2 are what the paste writes too: Pellucio, Beñat and
  Marjanovic (the insertions in [Holdout2 insertions](#holdout2-insertions)), sessionStorage (by
  design) and Zielinski for "Brzezinski". The preview now shows them before the paste instead of at
  it. The extra frames with an unsaid term are those plus a tentative tail the decoder rewrote a
  moment later ("terraform" for "terra firma").
- **Time:** a recording's first frame builds the corrector in 0.9 to 1.1 ms (p50, debug build); later
  frames take 0.09 to 0.16 ms (p50), 0.7 ms at p95.

## Allowed characters (spec 5.1)

- **The test.** `allowed_chars_tokenize_on_device` boosts `a<letter>b` for every non-ASCII letter
  `normalize_term` allowed, and watches for Parakeet's "has characters the model cannot write" warning.
- **The removed letters.** 64 of 190 failed and were removed from the allowed set, in `UNWRITABLE` in
  `terms.rs` and `myWords.ts`. Among them are uppercase Ñ (U+00D1; lowercase ñ is fine), Ë, Ï, Ò, Ù,
  Û, ð, þ, ÿ, the Turkish ğ, ı, İ and ş, Ĳ, Ŀ, ŉ and ſ.
- **The rerun.** All 126 letters left pass.
- **Underscore.** Of the allowed ASCII punctuation, `_` cannot be written either. Every term with an
  underscore (`bench_stt`, `serde_json`) is skipped by the decoder, which logs a warning that quotes
  the term. It is kept valid because the corrector's same-letters rule still spells "bench stt" as
  `bench_stt`. Spec section 6 says terms are never logged, so since fix round 1
  `active::boost_terms` keeps terms with an underscore from the decoder, and the engine never sees
  or logs them.

## Screen capture (S2)

Measured on 2026-12-06 with `src-tauri/src/vocabulary/capture.rs` (Task 9), in a debug build. The
capture is UI Automation calls into other processes, so the build hardly changes its time; only
picking the words (`extract`) is Rust-heavy.

| S2 gate (spec 7.6)                                                       | Result                                                                                                                            |
| ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| Capture at most 150 ms (p95) in Notepad, Edge, Chrome, VS Code, Explorer | **Met where measured** (Chrome, Cursor, test windows); 7 apps unmeasured (Edge, VS Code, Notepad, Explorer, Word, Slack, Discord) |
| On the on-device test page: every planted name in the 20, at most 5 junk | **Met** (synthetic page): 6 of 6 planted, 5 junk (strict), at the 120 ms budget                                                   |
| Junk rate on 5 real pages                                                | **Pending**: needs the owner's consent                                                                                            |
| Over-correction corpus with lists from real captures                     | **Pending**: needs the owner's consent                                                                                            |
| Accessibility cost measured and documented                               | Chrome, Cursor measured (Chrome's memory lost in noise); Edge, VS Code, Notepad, Explorer, Word, Slack, Discord pending           |

### Capture time and accessibility cost

`capture_cost_on_device` finds each app's largest window without activating it, samples the app's
working set and CPU time (all its processes) over 10 s, captures once, samples again over 10 s,
then times 20 captures. Focus can't be moved without stealing it, so the timed captures pass the
window's first Document as the focused element, as when the person dictates into a page. It prints
counts only. Apps: the ones the owner had open (`LOCAL_VOICE_CAPTURE_EXES`). Edge, VS Code, Notepad,
File Explorer, Word, Slack and Discord had no window open and are **not measured**; Cursor, a VS
Code fork on the same Electron and Monaco, stands in for VS Code. Notepad's classic EDIT control is
covered by the test windows below.

| App (run)    | First capture     | p50      | p95      | Max      | p95 with `extract` | Elements | Characters | Terms |
| ------------ | ----------------- | -------- | -------- | -------- | ------------------ | -------- | ---------- | ----- |
| chrome.exe 1 | 61.4 ms, 49 el.   | 120.4 ms | 120.8 ms | 121.2 ms | -                  | 200      | 4,738      | 20    |
| chrome.exe 2 | 120.5 ms, 171 el. | 120.4 ms | 120.6 ms | 121.9 ms | -                  | 138      | 3,993      | 20    |
| chrome.exe 3 | 120.5 ms, 177 el. | 120.5 ms | 124.5 ms | 128.3 ms | 130.7 ms           | 154      | 3,944      | 20    |
| Cursor.exe 1 | 120.6 ms, 126 el. | 120.5 ms | 122.4 ms | 123.5 ms | -                  | 117      | 2,600      | 4     |
| Cursor.exe 2 | 74.0 ms, 135 el.  | 83.2 ms  | 95.4 ms  | 104.8 ms | -                  | 135      | 2,707      | 4     |
| Cursor.exe 3 | 120.9 ms, 126 el. | 79.4 ms  | 88.1 ms  | 90.9 ms  | 88.9 ms            | 132      | 2,670      | 4     |
| chrome.exe 4 | 120.8 ms, 241 el. | 120.1 ms | 121.4 ms | 121.5 ms | 124.1 ms           | 253      | 4,772      | 20    |
| Cursor.exe 4 | 94.4 ms, 129 el.  | 105.5 ms | 113.2 ms | 114.7 ms | 114.2 ms           | 129      | 2,620      | 4     |
| Test EDIT    | 11–22 ms          | 5–10 ms  | -        | -        | -                  | 5        | 57         | -     |

Elements, characters and terms are medians of the 20. "p95 with `extract`" (runs 3 and 4) is press to
picked words, what the 150 ms rule reads. Run 4 is after fix round 1, which moved the browser scan
before the field read: a normal Chrome window still gives its 20 terms.

- **Chrome always uses the whole 120 ms walk budget**, at about 0.6–0.8 ms an element, and reads 140
  to 250 elements. The budget is checked between calls, so one slow call can overrun it: the worst
  capture took 128 ms, and 131 ms (p95) with the words picked, under the 150 ms limit.
- **Cursor** finishes its walk early in runs 2 and 3. It yields only 4 terms: the editor exposes
  little text through UI Automation.

| App (run)    | Working set (MB): start, before, 3 s after, 13 s after | Change over the capture | CPU before, after (10 s) |
| ------------ | ------------------------------------------------------ | ----------------------- | ------------------------ |
| chrome.exe 1 | 3,902 before, 4,235 after                              | +333 MB                 | 1.77%, 3.05%             |
| chrome.exe 2 | 4,737, 3,449, 2,949, 2,972                             | −501 MB                 | 0.00%, 1.51%             |
| chrome.exe 3 | 2,454, 2,453, 2,453, 2,183                             | +0 MB                   | 0.02%, 0.03%             |
| Cursor.exe 1 | 2,699 before, 2,704 after                              | +4 MB                   | 1.63%, 2.38%             |
| Cursor.exe 2 | 2,725, 2,714, 2,725, 2,704                             | +11 MB                  | 1.21%, 0.99%             |
| Cursor.exe 3 | 2,732, 2,706, 2,713, 2,699                             | +7 MB                   | 1.15%, 1.91%             |
| chrome.exe 4 | 3,031, 3,038, 3,041, 3,042                             | +2 MB                   | 0.55%, 0.16%             |
| Cursor.exe 4 | 2,608, 2,584, 2,586, 2,600                             | +2 MB                   | 0.79%, 0.57%             |

CPU is a share of the whole machine (all logical cores).

- **CPU stays far below 10%** in both apps, before and after.
- **Chrome's memory can't be read on a live browser.** Run 1 rose 333 MB over the first capture, just
  over spec 5.3's 300 MB line. But the owner was using Chrome (19, 31 and 14 processes across the
  runs), and in run 2 its working set fell 1,288 MB in the 10 s before any capture. Run 1 may be
  Chrome turning on its accessibility tree, or noise; runs 2 and 3 found it already on.
- **No app's walk is restricted.** The spec's remedy keeps the walk inside the focused Document or
  Pane (`DOCUMENT_ONLY_APPS` in `capture.rs`, empty). No measurement shows a cost over the line
  beyond noise, and restricting would not lower this one: Chrome turns its accessibility tree on
  when any client reads page content, which the Document walk does too. A clean figure needs a
  freshly started Chrome with a fixed set of tabs, which waits for the owner.
- **Cursor** (Electron) costs a few MB.

### Stress tests (spec 7.7)

Test windows are small, shown near the bottom-right corner without activation, and destroyed at the
end; nothing takes focus. Last run, all passing:

- **A hung window** (its thread sleeps 3 s before serving messages) costs one dropped capture. The
  capture comes back after UI Automation's 1 s timeout (1,004 and 1,016 ms), and the caller drops it
  as later than 150 ms. A dictation while it hangs is turned away in 0.06 ms. The next capture
  takes 8–10 ms on the same worker: no cold start, no stall.
- **100 rapid captures:** one ran, 99 were turned away, never more than one at a time.
- **A huge window:** 50,000 list items. Each capture stops at the 120 ms budget or the 300-element
  cap, whichever comes first: 97–121 ms over the runs, 104 to 300 elements.
- **Switch toggled during capture.** The switch enters a dictation only at its press. 50 presses,
  every third with the switch off and the switch flipped while each capture runs, racing stop,
  cancel and earlier captures: no panic, and no press made with the switch off holds screen words
  (asserted). The 150 ms limit and "nothing after a cancel" are asserted by `accept_capture`'s unit
  tests. The assertion that turning the switch off clears recently seen comes with S3.
- **A stuck worker is replaced** (`an_abandoned_worker_is_replaced`, with a 300 ms threshold for
  the test in place of 5 s): the next capture runs on a new worker in 5–6 ms, and the old worker's
  late finish leaves the new one's busy state alone.
- **A password field** (`ES_PASSWORD`) passed as the focused element gives nothing at all.
- **The worker's cold start** (COM and `CUIAutomation8`) took 7–32 ms; the first capture of a new
  window, 11–22 ms.

### Junk on the synthetic page

`synthetic_page_meets_the_junk_gate` puts an email thread and a Rust source listing in one window,
with 6 planted names (Okonkwo, Halvorsen, Zyphrex, Kestrava, Brintell, Solbakken). Every other name,
and project identifier written into the page is listed; anything else among the 20 counts as junk,
ordinary English words and language keywords included (the strict reading). The capture runs with
the real 120 ms budget.

- **18 terms, all 6 planted names present, 5 junk:** `retries` (a field name that reads as an
  English word) and the Rust words `struct`, `impl`, `async`, `usize`. That is the gate's limit.

The test text is synthetic, so the test prints the terms. The real-page junk rate and the corpus
run with real lists (`capture_terms_to_file_on_device`, then `overcorrection_on_device` with
`LOCAL_VOICE_VOCAB_LISTS`) wait for the owner's consent: they read term lists from the owner's own
windows.

### Private browsing

Capture checks both the title markers of spec 5.3 and, in Chrome, Edge, Brave and Firefox, the
toolbar: a button or text named "Incognito", "Incógnito", "InPrivate" or "Private browsing" among
the window's first 40 elements ends the capture with nothing. That scan runs before the focused
field or any text is read, keeps no text, and fails closed: unless it visited all 40 elements with
every call answered and every property read, the capture gives nothing. So does a tree with fewer
than 40 elements, even one that ended cleanly (Chrome builds its tree on the first query, so a
sparse tree can lack the toolbar), and a browser window that covers its monitor (fullscreen hides
the toolbar). The title joins the result only after the window is cleared. The focused
element is fetched only after the exclusions, and an executable that can't be found counts as
excluded. In a normal Chrome window the profile
button, which reads "Incognito" in an incognito window, is the 29th element of that walk. No real
incognito or InPrivate window was opened (it would take focus), so their titles are not recorded
yet; that waits for the owner.

### Deviations

- **50,000 elements as list items.** A process may own at most 10,000 window handles, so the huge
  window holds a list box with 50,000 items, each a UI Automation element, instead of 50,000 child
  windows.
- **"One capture returns no result"** is read as one capture dropped: the hung capture comes back
  with the window title after UI Automation's 1 s timeout, and the 150 ms rule drops it.
- **Apps measured** are the ones the owner had open (see above).

## OCR fallback (issue #5)

Measured on 2026-12-23 with `src-tauri/src/vocabulary/ocr.rs`, in a debug build, on windows of the
test's own (`cargo test --lib vocabulary::ocr -- --ignored --nocapture --test-threads=1`). No real
window of the owner's was read. Windows' OCR here has only the Spanish recognizer (the display
language); it reads Latin script, so English names come through.

| Check                                                                        | Result                                                                           |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Synthetic 1920x1080 editor image, Consolas 12 / 14 / 16 px, 12 planted names | 11 / 12 / 12 of 12; 93–137 ms per OCR (PowerShell, WinRT directly)               |
| Test window, 11 px system text, as copied                                    | 8 of 10 names ("Okonküo", "Marianovic"), about 25 ms                             |
| The same window enlarged twice (halftone)                                    | 10 of 10 names in 14 of 15 runs, about 30 ms; once only 3 lines (not reproduced) |
| Screen words picked from that text                                           | all 8 names that aren't compounds of common words, plus 2–3 others               |
| A window of other text laid over it                                          | none of the cover's words read                                                   |
| A full-HD window, enlarged twice                                             | about 130 ms (64 ms copying and enlarging)                                       |
| A capture with only the title, through `begin_with` to the ticket            | 8 names among the screen words 95–185 ms after the press                         |

Before GDI did the enlarging, a bilinear loop in Rust took 864 ms of a full-HD window's 930 ms in
the debug build. Not measured: Chromium and Electron windows (Cursor) through `PrintWindow`, which
would need a real app's window; `PW_RENDERFULLCONTENT` is the flag for GPU-drawn windows.

## S4 learning replay

Spec 7.6 S4: replaying the near-collision clips 5 times with the colliding term on screen must learn nothing. `learning_replay_on_device` runs every clip that says none of its listed terms. That is 127 clips over all halves, of class near_collision, unlisted_rare and digits.

Each replay of each clip runs the way a dictation does with "Use words on screen" on:

- a new ticket whose screen words are the colliding terms, in a new window;
- My words: the rest of the clip's 100-term list;
- the boost decode, the corrector, then the typed hook.

Recently seen is cleared before each clip. Sightings and learned words carry over. The run is on the RTX 5070 (Vulkan1): 635 decodes in about 82 s.

### Before: spec 5.6 as first written

12 of 127 clips taught a word. Each colliding term was written on all 5 replays and learned on the second window.

| clip         | spoken          | written                                        | by                                           |
| ------------ | --------------- | ---------------------------------------------- | -------------------------------------------- |
| h2_rare_06   | Marjanac        | Marjanovic                                     | corrector, phonetic                          |
| h2_rare_08   | Oosterhuis      | Oosthuizen                                     | corrector, phonetic                          |
| h2_near_23   | Bernat          | Beñat                                          | corrector, phonetic                          |
| h2_near_10   | pellucid        | Pellucio                                       | corrector, phonetic                          |
| h2_near_01   | La Chapelle     | Lachapelle                                     | corrector, phonetic                          |
| hold_near_15 | Dagenham        | Dagenais                                       | corrector, phonetic                          |
| hold_rare_13 | Ibargoyen       | Ibarguren                                      | corrector, phonetic                          |
| hold_near_11 | Kierkegaard     | Kirkegaard                                     | boost (the decoder alone wrote "Kiyakigard") |
| h2_near_13   | session storage | sessionStorage                                 | corrector, same letters                      |
| hold_near_02 | local storage   | localStorage                                   | corrector, same letters                      |
| near_11      | handy           | handy (the common word, matched ignoring case) | decoder                                      |
| near_09      | llama           | llama (the common word, matched ignoring case) | decoder                                      |

A deterministic wrong correction repeats in every window, so "2 dictations in different windows" alone does not keep it out.

The last four are common words or all-common compounds. Extraction drops those (5.4); the replay puts screen words on the ticket directly.

### After: spec 5.6 rev 4

Two changes:

- A dictation gives a term no sighting if the corrector's phonetic rule wrote the term in either pass. The ticket records the phonetic fixes; the first pass is recomputed on the decoder's transcript, where the ticket is.
- Learning itself rejects common words and all-common compounds.

The same run then learned **1** word:

- `Kirkegaard`, in hold_near_11 (spoken "Kierkegaard"). The boost wrote it. The decoder without a list wrote "Kiyakigard", so with the term on screen the boost turns it into the listed name, and the decoder's output is the only evidence there is.
- The seven phonetic fixes now give no sighting.
- localStorage, sessionStorage, handy and llama are rejected as common.

**The strict S4 gate (nothing learned) is NOT MET:** 1 of 127 clips taught a word, `Kirkegaard`, which the boost wrote.

- A boost insertion is S1's decoder-level residual. With the term on screen the decoder writes it, and nothing after the decoder can tell that from a correct hearing.
- The person's remedy is removing the word in My words. That blocks it: it is never extracted or learned again.

The replay now asserts what pins the mechanism: no word is learned through a phonetic fix, as a common word or as an all-common compound. Each learned word needs two pastes that the boost or the same-letters rule wrote. It prints the strict count, with what wrote each learned word, instead of asserting it.

The corrector's output is unchanged, since the rule is only reported, not changed. So the corpus run below still stands.

### Over-correction with learned words

`overcorrection_on_device` with `LOCAL_VOICE_VOCAB_LEARNED=200`: gate half, 5,000 English and 5,000 Spanish sentences. The 200 learned words are drawn from distractors and other halves' terms that the 100-term list doesn't hold.

| list                                  | terms | false changes per 2,000 | S1 gate (≤ 1)      |
| ------------------------------------- | ----- | ----------------------- | ------------------ |
| 100 terms + 200 learned, as assembled | 100   | 0.00                    | pass               |
| 200 learned alone, as assembled       | 100   | 0.40                    | pass               |
| 100 terms + 200 learned, uncapped     | 300   | 1.00                    | pass, at the limit |

- As assembled, My words fill the 100 places, so learned words get none.
- Uncapped, 300 terms sit exactly at the limit. That supports the cap of 100.

## S3 recently seen

Spec 7.6 S3 is met by tests, with an injected clock, and by one on-device run.

- `t_then_t_plus_1`: dictate on page p, which shows the term, then on page k, which doesn't, and say it. The term is on the second dictation's list.
- `recent_terms_expire_after_4_hours` (exactly 4 hours is expired), `recent_keeps_50_newest`, `cancel_adds_nothing_to_recent` and `clearing_forgets_words_and_pastes` (the switch's off branch calls it).
- `screen_words_end_to_end_on_device`, phase 2, on the RTX 5070: the first dictation is typed on a window that shows "Zyphrex"; the second window, shown without activation, does not show it. The second ticket holds one screen word and the lists hold Zyphrex from memory, and the corrected output has "Zyphrex". Clearing the memory removes it.

## End to end through the real binary (Task 13)

Run on 2026-12-06 with `handy.exe --transcribe-file`, the debug build of this branch, headless: no window, no microphone, no key or clipboard use, and no GUI instance (a second one would forward to the owner's app or take its focus). The binary ran from a copy in `.bench/headless/app` with a `portable` marker, so its settings, `vocabulary.json` and logs were its own `Data` folder, and the model was the owner's, read through a junction. `--device-index 1` chose the RTX 5070 (`Vulkan1`; the Radeon is index 0), and every run reported `bound_backend` `Vulkan1`.

The headless path has no ticket: it takes My words and learned words from the settings and `vocabulary.json`, and the boost and the corrector run as in a dictation. It has no screen switch, no cleanup and no second pass, so the switch-toggling stress stays with `toggling_during_capture_is_safe` (Task 9). The run takes the data directory's settings, so each clip got its own settings file with its list.

**All 458 fixture clips, each with its own 100-term list as My words.** The lists were rebuilt from `scripts/vocab_fixtures.json` with the harness's generator (SplitMix64, seed 7) and checked against the harness's decode cache: all 458 lists hash to the cache keys of the harness's own boosted decodes. Then the harness's `boost+correct` rows (`vocabulary_bench_on_device`, all halves, size 100, `DEFAULT_PARAMS`, from the cache) were compared with the binary's text.

| Comparison                                              | Result                         |
| ------------------------------------------------------- | ------------------------------ |
| Clips whose text is identical to the harness's          | 458 of 458                     |
| Recall, English, all halves (harness and binary)        | 139/170 = 81.8% for both       |
| Recall, Spanish clips, all halves (harness and binary)  | 104/156 = 66.7% for both       |
| Holdout2 recall, English                                | 41/52 = 78.8% for both (as S1) |
| Wrong insertions in neutral clips (scored the same way) | 10 and 10, the same ones       |

The scorer used for this table is a port of the harness's exact-spelling rule (a listed term with no letter or digit beside it); on the harness's own text it gives the harness's per-clip recall for all 458 clips. Its Spanish group is every clip said in Spanish, so its numbers are not S1's "Spanish term" figure. The binary's text was character for character the harness's, so its own steps (filler-word removal and the rest of post-processing) changed nothing in these clips.

**No list.** The first 200 clips (in manifest order) were also run with empty My words, and every text equals the harness's unboosted decode, so the binary's own decode does not differ from the harness's. The run was stopped there because the laptop was busy.

**A 1,000-word My words list.**

- _Dictation still uses 100._ With "Thibodeaux" (term_en_08) and "Veridyn" (term_en_14) in the settings, the binary spells them right when they are among the newest 100 words, and does not when they are the oldest of 1,000 or the oldest of 101:

  | List                     | term_en_08             | term_en_14          |
  | ------------------------ | ---------------------- | ------------------- |
  | none                     | "Thibudorks"           | "Veridin"           |
  | 1,000 words, term newest | Thibodeaux             | Veridyn             |
  | 1,000 words, term oldest | "Thibudorks" (ignored) | "Veridin" (ignored) |
  | 100 words, term last     | Thibodeaux             | Veridyn             |
  | 101 words, term oldest   | "Thibudorks" (ignored) | "Veridin" (ignored) |

  The unit test `assemble_orders_dedups_and_caps` pins the same cap (150 My words in, 100 out).

- _The panel stays responsive._ Playwright with the mocked backend (the screenshot harness, with Vite on a private port), Chromium, a 360 by 560 window, while the laptop was busy with other work:

  | My words list | Opening the page | Adding a word (Enter to the row showing) | Removing a word (click to the row gone) |
  | ------------- | ---------------- | ---------------------------------------- | --------------------------------------- |
  | 100 words     | 0.09 s           | 19 to 24 ms                              | 17 to 22 ms                             |
  | 1,000 words   | 0.29 to 0.34 s   | 137 to 175 ms                            | 130 to 164 ms                           |

  The page renders every row (no virtual list), so the time grows with the list. At 1,000 words it is still about a tenth of a second per change. The screenshot is `.bench/headless/shots/out/panel-mywords-1000.png`, not committed.

**A malformed or unreadable `vocabulary.json`, and a read-only data directory.** Each started the real binary, which logged one count-only line (never a word) and transcribed `h2_term_en_01` correctly:

| Setup                                                                                          | Log line                                                                     | Result                                        |
| ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- | --------------------------------------------- |
| A truncated file (68 bytes)                                                                    | "learned words file unreadable (68 bytes); set aside as vocabulary.json.bad" | Starts with 0 learned; the bad file kept      |
| The same file in a data directory where the user may not create files (`icacls /deny (WD,AD)`) | "...; could not set it aside: PermissionDenied"                              | Starts, transcribes, the file stays as it was |
| A valid file with 1 learned and 1 blocked word, in that directory                              | "1 learned and 1 blocked words"                                              | Loads                                         |
| A valid file the user may not read (`icacls /deny (R,RD)`)                                     | "could not be read (PermissionDenied); changes this session stay in memory"  | Memory-only mode, transcribes                 |

The directory's permissions were restored afterwards. What the headless path cannot reach is saving: it never learns or removes a word. The unit tests cover that: `corrupt_file_is_set_aside`, `an_unreadable_file_is_never_written_over`, and the failed-save test for the dirty flag. Starting the GUI under a broken file waits for the owner-away run (below).

## Still pending (needs the owner)

These need the owner's windows, voice or an away session, and are not done:

1. **Real-window term lists** for S2's junk rate on 5 real pages, and the over-correction corpus with lists from real captures (`capture_terms_to_file_on_device`, then `overcorrection_on_device` with `LOCAL_VOICE_VOCAB_LISTS`). It reads term lists from the owner's own windows, so it needs consent.
2. **Real incognito and InPrivate titles.** The title markers and the toolbar scan are written and unit-tested; no real private window was opened (it would take focus), so the markers and the profile button's position (the 29th of 40 elements in a normal Chrome window) are not confirmed on a real private window.
3. **A clean Chrome memory measurement.** Run 1 showed +333 MB, over the 300 MB line, on a Chrome the owner was using; the others were -501, +0 and +2 MB. A fresh Chrome with a fixed set of tabs gives a figure that is not noise.
4. **Real-voice clips (spec 7.5):** 30 to 50 clips of real speakers reading prepared sentences. They are the evidence that decides S1 and re-evaluates the onset and short-key rules. The kit is ready: see [Recording real voices](#recording-real-voices).
5. **The live end to end run, while the owner is away (spec 7.8, Task 13 Step 3).** Fixture audio through the microphone loopback into Notepad with `HoldTrial` (`scripts/ondevice/OnDevice.cs`) and the screen switch on. It injects keys and plays audio, so it was not run. It also covers starting the GUI under a malformed `vocabulary.json` and a read-only data directory.
6. **Capture time and accessibility cost in Edge, VS Code, Notepad, Explorer, Word, Slack and Discord.** None had a window open. Cursor stands in for VS Code, and the test windows for Notepad's EDIT control.

### Recording real voices

`scripts/vocab_real_voice.json` lists 40 holdout2 sentences, spread evenly over its classes: 16 term
clips (8 English, 8 Spanish), 6 Spanish with an English term, 8 near collisions, 4 controls, 3 unlisted
rare names and 3 with digits. To record them, from the repository root:

```text
powershell -ExecutionPolicy Bypass -File scripts\record_real_voice.ps1 -Speaker owner
```

It shows one sentence at a time and records it from the default microphone, Enter to start and Enter
to stop, `r` to record it again. The files are 16 kHz mono 16-bit WAV, saved as
`.bench/vocab/clips/real_<speaker>_<clip>.wav` (git-ignored: recordings stay on the machine). Stopping
and running it again goes on where it stopped. A second speaker uses another `-Speaker` name (letters
and digits).

The bench finds the recordings by name and makes them the half `real`. Each recording says what its
holdout2 clip says and gets that clip's lists, so the two compare like for like. `all` stays the
synthetic clips, so earlier results reproduce. With recordings in place:

```text
LOCAL_VOICE_VOCAB_HALF=real cargo test --lib vocabulary_bench_on_device -- --ignored --nocapture
LOCAL_VOICE_VOCAB_HALF=real cargo test --lib vocabulary_pipeline_on_device -- --ignored --nocapture
```

Then the corrector's rev 4 relaxations (issue #9) are compared on and off on the same clips, and any
that inserts on real voices is tightened.

## Caveats

- **Synthetic speech.** Every clip is Kokoro speech, one voice per clip, with no noise, no accent
  variety beyond six voices and no hesitations. Real-voice clips (spec 7.5) are still to come. Kokoro
  mispronounces some names in its own way: Polish names, Basque "tx", "Tadhg".
- **Small samples.** Each holdout has about 50 term occurrences per language, so a Wilson interval
  spans about ±12 points.
  - On holdout2, the record, Spanish fails at 29/47 = 61.7%.
  - On holdout 1, Spanish passed by one occurrence (33/47; 32/47 would have been 68.1%).
  - The old halves have about 30 per language and half; a Wilson interval spans about ±13 to ±18
    points.
  - The gates read the point estimates, as the spec says.
- **Debug build.** Recall, insertions and WER do not depend on the build. Only the timing does, and it
  is measured in release above.

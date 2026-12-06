# LLM-based post-recognition correction of ASR transcripts using a glossary or contextual text (focus: small local LLMs, ~1-8B)

Scope note: the research ran to about 17 tool calls. The primary sources read in full or in large part were Apple's RAG entity-correction paper (arXiv 2409.06062), the classroom-lecture NE revision paper (arXiv 2506.10779, full text), and the rare-word GER paper (arXiv 2505.17410, result tables). The other sources were read at abstract or search-snippet level, and these are flagged where it matters. Stack context: Qwen3-4B instruct (non-thinking), llama.cpp, RTX 5060 laptop GPU, an existing per-dictation cleanup pass in English and Spanish, and a latency budget of a few hundred ms.

## 1. How well do LLMs fix misrecognized names, jargon and rare words when given a word list or context, and what does the key research show (GER, retrieval/phonetic-augmented correction, benchmarks, industry papers)?

### Takeaway

LLM correction gives large gains on entities and rare words (roughly 30-74% relative named-entity error reduction) only when the context is filtered down to a few phonetically plausible candidates, or when the model is fine-tuned for the task. Zero-shot "here is the transcript, fix it" prompting barely moves rare-word recall. Dumping a whole context document into the prompt can make entity WER much worse, even with GPT-4o-class models. Almost all published numbers come from models of 7B or larger, or from API models. No paper tested Qwen3-4B or a similar 3-4B instruct model on glossary-driven correction.

### Cited Findings

**Retrieval or phonetic candidates plus LLM (the most relevant pattern):**

- Apple (Pusateri et al., 2024). Entities from a 2.6M-entry database are retrieved with "Acoustic Neighbor Embeddings" (a 40-dimensional phonetic or orthographic embedding) and fed to OpenLLaMA 7B with rank-4 LoRA. Relative WER reductions were 32.6% (head), 35.3% (torso) and 39.0% (tail entities) on synthetic voice-assistant queries, and 7.7% on STOP. Out-of-domain queries did not degrade on average. Top-1 retrieval recall was about 84-85% with acoustic-neighbor embeddings versus about 53-60% with BM25 — [arXiv 2409.06062](https://arxiv.org/html/2409.06062v1)
- Apple-affiliated (Lei, Na, ..., Pusateri, Van Gysel et al., 2024). The LLM first detects named entities without context, then uses them to retrieve phonetically similar entities from a personal database, which are fed back as context. Up to 30.2% relative WER reduction and 73.6% relative named-entity error reduction on a voice-assistant task (abstract only; model size not stated) — [arXiv 2409.15353](https://www.arxiv.org/abs/2409.15353)
- Classroom lectures (Trinh, He, Whitehill, 2025). Pipeline: Whisper large-v3, then Flair NER on the transcript and on the slides, then Double Metaphone matching of transcript entities against slide entities, then an LLM revision prompt that receives only the matched candidates plus per-entity ASR confidence. Named-entity WER fell from 32.3% to 22.7% (GPT-4o-mini; 30% relative), 22.9% (GPT-4o) and 24.8% (Llama-3.1-70B). Non-entity WER stayed at about 7.0%. Gains held across ASR models: Canary-1B 36.6% to 26.8%, Whisper-small 39.3% to 29.5%, Whisper-medium 36.0% to 26.8% — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- In the same paper, phonetic matching alone (no LLM, replacing the entity with a random same-type similar-sounding entity from context) already cut named-entity WER from 32.3% to 25.3%. It also produced errors such as "margaret mead" becoming "margaret mit", which the LLM step avoided — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Context-assisted retrieval with GPT-4o-mini as corrector reports up to 67.4% higher keyword-selection recall (snippet-level only) — [EMNLP 2025 Findings](https://aclanthology.org/2025.findings-emnlp.203.pdf)
- Amazon: a post-editing Transformer that attends to phoneme information of mis-transcribed entity mentions before entity retrieval (pre-LLM design, read at abstract level) — [Amazon Science](https://assets.amazon.science/b1/08/ff1fed594cf9803db0253c92c9dd/asr-error-correction-with-augmented-transformer-for-entity-retrieval.pdf)
- DANCER (LREC 2024) targets the growth in phonetic confusion as the entity list gets larger, using entity descriptions to disambiguate — [ACL Anthology](https://aclanthology.org/2024.lrec-main.387.pdf)

**Generative error correction (GER) with rare-word lists, fine-tuned versus zero-shot:**

- Yamashita et al. (Interspeech 2025) fine-tuned GPT-4o-mini and Llama-3.3-70B (Japanese: Llama-3.1-Swallow-70B) on synthetic rare-word data with Whisper-large-v3-turbo 5-best output. On MedTxt (Japanese medical), rare-word recall went from 27.6% (Whisper) to 29.8% with zero-shot prompting, 85.0% with fine-tuned GER, and 87.4% with fine-tuned GER plus simplified phonemes. CER went from 18.8% to 17.6%, 8.6% and 7.8% respectively. On EDGAR (English financial), WER went from 16.0% to 14.7% zero-shot and 13.8% with the proposed method; recall went from 74.7% to 81.1%. On LibriSpeech (WER 2.7%), gains were tiny (2.7% to 2.5%), and rare-word precision fell from 98.7% to 96.4%. The paper does not clearly state how the rare-word list is supplied at inference — [arXiv 2505.17410](https://arxiv.org/html/2505.17410)
- In the same paper, Llama-70B zero-shot slightly worsened WER/CER on several sets (LibriSpeech 2.7% to 2.8%, CSJ eval1 15.5% to 15.8%). Most GPT-4o-mini results beat the Llama results — [arXiv 2505.17410](https://arxiv.org/html/2505.17410)
- HyPoradise (NeurIPS 2023) has over 334K N-best/reference pairs. Fine-tuned LLM GER can beat the N-best oracle WER, and LLMs can recover tokens missing from every N-best hypothesis — [arXiv 2309.15701](https://arxiv.org/html/2309.15701v1)
- Ma et al. (Cambridge, 2023): zero-shot ChatGPT correction using only the 1-best hypothesis "may degrade performance"; N-best input helps — [arXiv 2307.04172](https://arxiv.org/abs/2307.04172)

**Benchmarks:**

- ContextASR-Bench (2025) has up to 40,000 entries and more than 300,000 named entities across more than 10 domains, in English and Mandarin. It is evaluated without context, with coarse context (domain label) and with fine context (entity list), using NE-WER and NE-FNR. LLM-backbone audio models beat conventional ASR "by a wide margin", but "ample room" remains. I did not retrieve per-model numbers — [arXiv 2507.05727](https://arxiv.org/pdf/2507.05727); [HF card](https://huggingface.co/datasets/MrSupW/ContextASR-Bench/blob/aa6a30c9b781d7942a8e3d69d8de372e645aca0d/README.md)
- ProfASR-Bench names a "context-utilization gap" in professional-talk ASR (title and snippet only) — [arXiv 2512.23686](https://arxiv.org/html/2512.23686v1)

**Industry (dictation products):**

- Wispr Flow treats names as a context problem: it uses the active app, a personal dictionary that is also auto-learned, and "limited, relevant text from the active app" (Context Awareness, on by default). Screenshots are a separate opt-in. The company advises disabling Context Awareness for sensitive work — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-Context-Awareness); [Wispr blog](https://wisprflow.ai/dictation-blogs/speech-to-text-how-it-works)
- Wispr claims its Canto-2 model raised correctly recognized "difficult names and terms" from 41% to 69% over Canto-1. This is a company claim, not independently verified — [9to5mac](https://9to5mac.com/?p=1083505)
- Wispr states that users expect transcription plus LLM formatting within about 700 ms of stopping speech, with about 200 ms budgeted for LLM inference — [Wispr engineering post](https://wisprflow.ai/post/technical-challenges)

### Inferences

- The consistent design across Apple, the classroom paper and the A-STAR/PMF-CEC line is: detect suspect spans, retrieve a few phonetically close candidates, and let the LLM decide in context whether to substitute. The LLM is a disambiguator and verifier, not a free rewriter. This is the pattern most likely to transfer to a 4B model, because it shrinks the task to "pick one of K or keep".
- Zero-shot prompting without fine-tuning or candidate filtering gives roughly no gain on rare words even for GPT-4o-mini and Llama-70B (MedTxt recall +2 points). A 4B model zero-shot should be expected to do no better. The value has to come from the retrieval or phonetic layer that decides what goes into the prompt.
- Gains are largest when the baseline is weak on the entity (tail entities, medical terms) and near zero when the ASR is already strong (LibriSpeech). With a strong modern ASR, expect improvement mostly on proper nouns and jargon, not on overall WER.

### Gaps

- No paper found that evaluates Qwen3-4B, Llama-3.2-3B, Phi-3/4-mini or Gemma-2/3 (2-4B) on glossary-driven ASR entity correction. All glossary results above use 7B+ fine-tuned models or API/70B models.
- I did not retrieve numbers for CopyNE, Amazon/Microsoft "contextual spelling correction" (CSC), the GenSEC challenge, or PMF-CEC/ED-CEC. Those papers exist (PMF-CEC at [arXiv 2506.11064](https://arxiv.org/pdf/2506.11064), ED-CEC at [arXiv 2310.05129](https://arxiv.org/pdf/2310.05129)) but their figures were not checked.
- ContextASR-Bench per-model NE-WER with versus without the entity list was not retrieved.

## 2. Does phonetic matching help, how do production systems pick which glossary entries to show the LLM, and how does performance scale with list or context length?

### Takeaway

Yes. Phonetic pre-filtering is the single most consistently helpful component. Showing more context is often harmful: a full lecture-slide context raised named-entity WER from 32.3% to 43.4%, and going from 1 to 5 retrieved candidates per query raised WER in Apple's system. Production-grade designs retrieve a handful of phonetically similar entries per suspect span. They do not dump the list.

### Cited Findings

- Full context versus filtered context (classroom paper). Giving GPT-4o-mini the entire slide context raised named-entity WER from 32.3% to 43.4%. Llama-3.1-70B reached 32.6% (no gain), and GPT-4o improved only slightly (30.6%). An LLM-generated context summary was also worse (GPT-4o-mini 38.6%, GPT-4o 54.2%, Llama-70B 47.4%; Llama non-entity WER rose to 8.2%). Phonetically and semantically filtered candidates gave 22.7-24.8%. The authors attribute the full-context failure to hallucination from long prompts: GPT-4o outputs were statistically significantly longer — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Double Metaphone was the phonetic matcher in that system (primary plus alternative code per word). The authors note it "could conceivably be swapped out" for a better similarity measure — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Apple: phonetic or orthographic acoustic-neighbor embeddings beat BM25 and T5 sentence embeddings for retrieval (top-1 recall about 84-85% versus 53-60%). A Euclidean distance threshold of 1.0 filtered candidates. Retrieving 5 matches per query instead of 1 did not help and sometimes hurt (head-set WER 4.68% to 4.83% with all-n-gram queries), "attributed to extra incorrect candidates confusing the model" — [arXiv 2409.06062](https://arxiv.org/html/2409.06062v1)
- Hotword LLM-ASR work deliberately mixes irrelevant distractor terms into training hotword lists to discourage over-reliance. Larger retrieval top-k adds distractors that hurt results (snippet-level) — [arXiv 2512.21828](https://arxiv.org/pdf/2512.21828)
- DANCER: phonetic confusion grows with entity-list size — [LREC 2024](https://aclanthology.org/2024.lrec-main.387.pdf)
- Yamashita et al.: a simplified LLM-generated phoneme representation of the 1-best hypothesis improved results and reduced over-correction. Full IPA caused overfitting to rare words: recall rose, but CER on CSJ eval1 jumped to 27.3% (from 15.5%) — [arXiv 2505.17410](https://arxiv.org/html/2505.17410)
- PMF-CEC: text-only correction misses rare words that sound alike but are spelled differently. Biasing lists are typically compiled from slides, meeting transcripts and contact lists — [arXiv 2506.11064](https://arxiv.org/pdf/2506.11064)
- Training-free selective retrieval: low-confidence domain-term spans trigger dictionary lookups, rather than retrieving for every word (abstract-level; arXiv 2609.30694) — [arXiv 2609.30694](https://arxiv.org/html/2609.30694)
- Child-speech study: adding previous-utterance context to Llama correction raised WER, contrary to the authors' expectation — [arXiv 2505.16212](https://arxiv.org/html/2505.16212)
- Wispr's current docs describe sending "limited, relevant text" from the active app. An earlier version of the page described broader inputs (on-screen text, file names in coding apps) — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-Context-Awareness); [earlier version](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)

### Inferences

- For our stack, the recommended selection logic is as follows. Tokenize the dictation and generate 1-3-word n-grams. Compute phonetic keys for each: Double Metaphone for English, and a Spanish-aware phonetic key or G2P plus phoneme edit distance for Spanish. Match them against the glossary and against entities or capitalized tokens harvested from on-screen text. Pass only the top 1-3 candidates per suspect span, under a distance threshold, to Qwen3-4B. With no candidates, skip the glossary part of the prompt entirely. This mirrors the three best-performing published systems.
- Scaling evidence (1 to 5 candidates hurts; full context hurts badly) suggests a hard cap on injected glossary tokens of roughly tens of tokens per dictation for a 4B model. A 200-2,000-token raw screen dump is the condition shown to fail even for GPT-4o-mini and Llama-70B. A 4B model is likely to be more susceptible, not less (inferred, not measured).
- Phonetic matching alone already captures much of the gain (32.3% to 25.3% NE-WER without any LLM). A deterministic phonetic-match step plus a cheap LLM accept/reject decision is a reasonable minimum viable design.

### Gaps

- No published curve of correction quality against glossary size (for example 10, 100 or 1,000 entries) for prompt-based correction with small models.
- No sources found on Spanish-specific phonetic algorithms used in ASR correction. Options include Spanish Metaphone variants and espeak-ng G2P with phoneme edit distance, but these are untested in the literature found.

## 3. Guardrails against hallucination and over-correction (constrained edits, list-only replacements, diff checks, confidence gating, n-best)

### Takeaway

Over-correction is real and large. Text-only LLM correctors broke 13-32% of already-correct transcripts in one 2026 study. The effective mitigations in the literature are: gating by ASR confidence (only touch low-confidence spans), restricting edits to retrieved candidates with an explicit "leave unchanged if no match" instruction, phonetic evidence, N-best hypotheses, and repair/damage evaluation rather than aggregate WER.

### Cited Findings

- Text-only correction by Gemini 2.5 Flash broke 13-32% of already-correct transcripts. With audio, the damage rate fell to 1-3%. On medical dictation, kept insertions cancelled the net WER gain. The authors recommend decomposing WER change into repaired tokens, damaged tokens and insertions (abstract-level) — [arXiv 2610.30385](https://arxiv.org/abs/2610.30385)
- Confidence-based filtering (Cambridge, 2024): routing only less-confident transcripts to the LLM avoids introducing errors into likely-correct ones, and "can improve the performance of less competitive ASR systems" (abstract-level; no numbers retrieved) — [arXiv 2407.21414](https://arxiv.org/abs/2407.21414)
- ChatGPT-style correction makes undesired edits. One multi-stage approach first estimates ASR confidence and sends only uncertain utterances to the LLM (snippet-level) — [arXiv 2310.11532](https://arxiv.org/html/2310.11532v1)
- Classroom-paper prompt guardrails (verbatim intent): act only on entities whose ASR probability is below a threshold; replace only if (1) both refer to the same thing, (2) the difference is plausibly an ASR error, and (3) the replacement preserves meaning; treat multi-word entities as one unit; "if no suitable similar-sounding entity exists, leave the entity unchanged"; "keep all other words, punctuation, and formatting unchanged"; the output is wrapped in delimiters. With this full prompt, non-entity WER stayed at 7.0% — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Ablation of those guardrail bullets ("short prompt"): GPT-4o-mini was unaffected (22.7%), but Llama-3.1-70B lost its entire gain (24.8% to 32.3%, the uncorrected baseline). The authors conclude the open model "appears to need" the explicit rules — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- RLLM-CF (training-free, GPT-4o) uses error pre-detection, then chain-of-thought sub-task correction, then reasoning verification, to stop LLMs modifying correct text. It reports 21%, 11%, 9% and 11.4% relative CER/WER reductions on AISHELL-1/2 and LibriSpeech (abstract-level) — [arXiv 2505.24347](https://arxiv.org/abs/2505.24347)
- Phonetic context reduces over-correction toward "formal written language" (Yamashita et al.). Rare-word precision still dropped slightly in some settings (LibriSpeech 98.7% to 96.4%) — [arXiv 2505.17410](https://arxiv.org/html/2505.17410)
- 1-best-only zero-shot correction can degrade WER; N-best input helps — [arXiv 2307.04172](https://arxiv.org/abs/2307.04172)
- Medical ASR: Gemini 1.5 Pro corrections helped weaker ASR systems but gave "minimal improvements or negative effects" on higher-performing systems (snippet-level) — [arXiv 2501.15310](https://arxiv.org/pdf/2501.15310)

### Inferences

- For a local 4B model, the safest output format is a constrained edit list rather than a full rewrite: for example `[{"from":"zaitz","to":"Seitz"}]`, where `to` must be a member of the candidate set provided. The application then validates and applies the edits deterministically. This makes "only-replacements-from-list" enforceable in code instead of relying on the model. llama.cpp's GBNF grammar or JSON-schema constrained decoding can force the shape, and even the enum of allowed `to` values. Note that no paper found directly compares JSON-edit output against free rewrite for ASR correction, so this rests on engineering reasoning (inferred).
- A post-hoc diff guard on any free-text path is cheap. Accept the output only if the token-level diff against the input touches spans flagged as suspects and every changed span maps to a glossary or screen candidate. Otherwise fall back to the cleanup-only output. Reject outputs whose length changes beyond a small ratio; the classroom paper observed longer outputs when the model hallucinated.
- Confidence gating: if the ASR engine exposes word-level probabilities (Whisper-family token logprobs do; Parakeet/Canary via NeMo can), pass per-candidate span confidence into the prompt, as the classroom paper does, and skip correction entirely when there are no low-confidence spans with phonetic matches. This also saves latency.
- Since the existing cleanup pass already rewrites text, merging glossary correction into the same free-rewrite prompt risks the 13-32% damage regime. A separate or structured sub-step, or a cleanup prompt that carries an explicit candidate table and "change only these spans" rule, is safer (inferred).

### Gaps

- No quantified over-correction rate for 1-8B models with glossary prompts was found.
- No paper directly compares structured JSON edits with free rewrite for this task.

## 4. Small-model specifics: how do Qwen3-4B, Llama-3.x-3B, Phi and Gemma-class models perform; prompt formats; JSON edits versus free rewrite; latency with 200-2,000 tokens of context on llama.cpp with prompt caching?

### Takeaway

The evidence on small models is thin but consistently cautionary. Model size matters for ASR error correction: Llama-3.2-1B gave smaller gains than 3.1-8B and sometimes increased WER. Even a 70B open model needed explicit guardrail instructions where GPT-4o-mini did not. No public benchmark of Qwen3-4B (or 3-4B peers) on glossary correction was found. On latency, llama.cpp reuses the KV cache for a shared prompt prefix by default (`cache_prompt`), so a fixed instruction prefix is nearly free and only the per-dictation suffix (candidates plus transcript) costs prefill time.

### Cited Findings

- Child-conversation ASR correction: LLaMA-3.1-8B consistently reduced WER across three Whisper models. LLaMA-3.2-1B gave smaller gains and slightly increased WER for Whisper-small on one dataset. The authors conclude "parameter size of the LLM is critical" — [arXiv 2505.16212](https://arxiv.org/html/2505.16212)
- A specialized 0.5B correction model reached 1.6%/3.6% WER on LibriSpeech dev sets. The authors argue LLMs "do not scale efficiently" for low-WER error correction; their model uses 15x fewer parameters — [arXiv 2405.15216](https://arxiv.org/pdf/2405.15216)
- Open versus closed sensitivity to prompt detail: Llama-3.1-70B needed the full rule list (24.8% versus 32.3% NE-WER with the short prompt), while GPT-4o-mini did not — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Run-time reference: NER took about 0.013 s per utterance. GPT-4o-mini revision took about 1.2 s per utterance through the API — [arXiv 2506.10779](https://arxiv.org/pdf/2506.10779)
- Apple used OpenLLaMA 7B with rank-4 LoRA, which performed as well as higher ranks or full fine-tuning. It used greedy decoding to limit overhead and reported no latency figures — [arXiv 2409.06062](https://arxiv.org/html/2409.06062v1)
- llama-server compares a new prompt with the slot's cached tokens and skips prefill for the common prefix. `cache_prompt` is on by default. `--cache-reuse N` (KV shifting for non-prefix reuse) is off by default. Recent builds add a host-RAM prompt cache (`--cache-ram`). A prompt change near the start invalidates reuse for everything after it — [llama.cpp discussion #13606](https://github.com/ggml-org/llama.cpp/discussions/13606); [Schmalbach write-up](https://www.vincentschmalbach.com/why-llamacpp-reprocesses-the-whole-prompt-after-every-tool-call-and-how-to-keep-the-kv-cache-warm/)
- Slot selection picks a "sufficient" longest-common-prefix match rather than the optimal one, which matters if multiple prompts share slots — [llama.cpp issue/discussion results](https://github.com/ggml-org/llama.cpp/discussions/13606)
- Wispr budgets about 200 ms for LLM inference within about 700 ms end-to-end — [Wispr](https://wisprflow.ai/post/technical-challenges)

### Inferences

- Prompt layout for caching: put the static system prompt, rules and few-shot examples first, so they stay a cached prefix across dictations. A slowly-changing user glossary can go next, but only if it is small and stable. The per-dictation retrieved candidates and the transcript go last. Do not put screen text or timestamps before the static rules, or every request becomes a full prefill.
- Latency estimate (inferred, not measured; no source found for RTX 5060 laptop prefill speed with Qwen3-4B). Prefill for a 4B Q4/Q8 model on a modern RTX GPU is typically in the thousands of tokens per second. So an uncached 1,000-2,000-token context likely costs a few hundred ms on its own, while a cached prefix plus about 100-200 new tokens costs tens of ms. Decode of a short JSON edit list (about 10-30 tokens) is far cheaper than regenerating the whole transcript. A structured edit output is therefore attractive for latency as well as safety. Benchmark this locally with llama-server's timings fields (prompt tokens processed versus cached, prompt_ms, predicted_ms).
- Given the 4B size, the published evidence implies: (a) keep the decision small (choose among 1-3 candidates or keep); (b) spell out explicit rules and "leave unchanged" defaults, since smaller open models are more prompt-sensitive; (c) include 2-4 few-shot examples showing both a correct substitution and a correct refusal (for example, phonetically similar but semantically wrong); (d) avoid thinking mode for latency, accepting lower reasoning quality. Point (d) is a trade-off the literature does not quantify for 4B models.
- If zero-shot Qwen3-4B proves unreliable, the Apple result (rank-4 LoRA on 7B matching full fine-tuning) and Yamashita's synthetic-data recipe (TTS of glossary-term sentences, run through your own ASR, giving pairs) suggest a small LoRA on synthetic error pairs from our own ASR is the most evidence-backed upgrade path. It is fully local-feasible (inferred).

### Gaps

- No benchmark numbers for Qwen3-4B, Qwen2.5-3B, Llama-3.2-3B, Phi-3.5/4-mini or Gemma-2/3-4B on ASR entity correction were found.
- No measured llama.cpp prefill throughput for Qwen3-4B on an RTX 5060 laptop was found; it must be measured locally.
- No source compares JSON or structured edits with free rewrite for ASR correction quality.

## 5. Spanish and bilingual considerations

### Takeaway

I found essentially no published evidence on LLM glossary-based correction of Spanish (or Spanish-English) ASR output. The design recommendations must be inferred from English, Japanese and Mandarin work. The Japanese results show that a language-appropriate phonetic representation matters, and that a poorly matched one (IPA) can badly hurt.

### Cited Findings

- Yamashita et al. tested English and Japanese. A simplified, language-appropriate phoneme representation helped both. TTS phonemes (ARPAbet or romanized kana) gave no gain in English and a slight gain in Japanese. IPA caused rare-word overfitting and large CER regressions — [arXiv 2505.17410](https://arxiv.org/html/2505.17410)
- Code-switching GER with LLMs exists (arXiv 2310.13013), but the language pair was not confirmed in the snippet — [arXiv 2310.13013](https://arxiv.org/pdf/2310.13013)
- Basque-Spanish bilingual domain-specific ASR rescoring was studied in Computer Speech & Language (2025); only the title was available — [CSL 2025](https://api.crossref.org/works/10.1016%2FJ.CSL.2025.101905)
- ContextASR-Bench covers only English and Mandarin — [arXiv 2507.05727](https://arxiv.org/pdf/2507.05727)
- West Frisian (low-resource) zero-shot LLM correction gave mixed or small WER changes. The table was garbled in the snippet, so the numbers are unverified — [arXiv 2605.19711](https://arxiv.org/html/2605.19711)

### Inferences

- English-centric Double Metaphone encodes English spelling-to-sound rules. Spanish orthography is much more phonemic, so a Spanish G2P (for example espeak-ng "es") plus phoneme edit distance, or a Spanish phonetic key (b/v merge, silent h, c/z/s seseo merge for Latin American Spanish, ll/y yeísmo), should match better. English names spoken inside Spanish dictation, a common case in tech jargon, need matching against both English and Spanish pronunciations of the glossary term. Generating keys under both G2Ps and taking the minimum distance is a cheap heuristic (inferred).
- Qwen3 is strongly multilingual, but small models are more likely to "translate" or normalize code-switched terms during a rewrite. The constrained edit-list format, which leaves untouched spans byte-identical, protects against unwanted translation of English jargon in Spanish text (inferred).
- Accents and diacritics: glossary matching should be accent-insensitive (normalize "Gómez" and "Gomez" for matching), but the replacement should use the glossary's canonical spelling (inferred).

### Gaps

- No Spanish or Spanish-English evaluation of LLM-based contextual ASR correction was found. Our own evaluation set (dictations with known glossary terms in both languages, including English terms inside Spanish speech) would be needed to measure repair and damage rates.

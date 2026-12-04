# Commercial and OS-Built-In System-Wide Dictation (STT into any app): Landscape as of Dec 2026

Research date: 2026-12-02. Many pricing and feature facts come from third-party review and affiliate blogs, often run by competing dictation vendors (Voibe, Spokenly, Lumevoice, Voicy, and others). These are flagged where they matter. Check vendor sites before quoting prices.

## Q1. Commercial dictation apps: company, funding, OS, local vs cloud, pricing, features, audience

### Takeaway

The well-funded leaders (Wispr Flow, Aqua Voice, Willow, Typeless) all run in the cloud and charge about $12/month. On-device processing is mainly found in smaller, indie, Mac-first apps (Superwhisper free tier, VoiceInk, MacWhisper, Monologue's Mac local mode, Utter) and in open-source or cheap tools (Handy, OpenWhispr, Spokenly local). On Windows, the local options are few, and most were Mac-first ports: Superwhisper (Windows since Dec 2025, reportedly less polished than the Mac version), Spokenly, Voibe, Handy and OpenWhispr. Dragon Professional, the legacy local Windows product, appears to have had no new desktop release in 2024-2026.

### Cited Findings

**Wispr Flow (Wispr Inc.)**

- Funding: $30M Series A led by Menlo Ventures (June 2025), with NEA and 8VC participating — [TechCrunch](https://techcrunch.com/2025/06/24/wispr-flow-raises-30m-from-menlo-ventures-for-its-ai-powered-dictation-app/). $25M led by Notable Capital (Nov 2025), bringing the total to about $81M at a reported $700M valuation, with ARR reportedly up 10x in 5 months — [The Bridge](https://thebridge.jp/2025/11/slug-wispr-flow-25m-funding-notable-capital).
- $280M Series B led by Menlo Ventures at a $2B valuation, announced Aug 17, 2026, bringing the total raised to $361M. New investors include Acrew, Forerunner, Goodwater, Peak XV, Together Fund and PLUS Capital — [TechCrunch, Aug 2026](https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/).
- The same article reports: a new in-house "Canto" speech-understanding model that the company says cuts error rates "from 30% to under 10%", following user-reported quality dips. Also a new meeting notetaker, an Android app (since Nov 2025), a hardware partnership with the Oasis ring, and "Wispr Interface Labs" led by Ariya Rastrow (ex-Amazon Alexa). Competitors named: Willow, Monologue, Aqua, Superwhisper, and "developers offering free or lower-priced tools to prosumers" — [TechCrunch](https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/).
- Windows version launched March 12, 2025. Free Basic plan; paid plans from $10/month at launch — [search summary of Wispr press release / finanzen.net](https://finanzen.net/nachricht/aktien/developers-are-ditching-their-keyboards-as-wispr-flow-expands-to-new-platforms-14312035).
- OS: Mac, Windows, iPhone, Android; no Linux. Cloud only, using in-house models (Canto-2), with no on-device mode. Free tier is 2,000 words/week; Pro $12/user/mo; Growth $18; Enterprise custom. Features: personal dictionary, voice snippets, file tagging in Cursor/Windsurf, camelCase/snake_case handling. Compliance: SOC 2 Type II, HIPAA, ISO 27001 — [Agentpedia comparison, updated Nov 26 2026](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Wispr markets heavily to "vibe coders", with dedicated pages for Cursor and similar tools — [wisprflow.ai/vibe-coding](https://wisprflow.ai/vibe-coding).

**Aqua Voice**

- OS: Mac, Windows, iPhone, Android. Cloud only, with no offline mode. Free tier is 2,000 words plus 3 meetings; Pro $10/mo annual or $12 monthly; Max $19/$24; Business $19/$24 per seat. Features: "Deep Context" (reads on-screen names for spelling), Edit Mode, "Aqua Pen" (sends circled screen content to an agent), MCP/CLI access. Privacy Mode, SOC 2 Type II, ISO 27001, and Zero Data Retention on Business. Aimed at technical users with many identifiers — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Aqua publishes its own "Voice Arena" benchmark, in which it ranks first at 80.5% zero-edit outputs (vendor-run, so a conflict of interest) — [usefulai / top5apps roundup summary](https://usefulai.com/tools/ai-dictation); Superwhisper scored 59.8% and Apple Dictation 34.5% — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Funding is unclear and the databases conflict: Tracxn says none, StartupIntros says $500K, PitchBook says $2.75M — [Tracxn](https://tracxn.com/d/companies/aqua-voice/__KPHXF_HNMa0ygP_jOfc1jqhp86bRxt3NLyyXzJBx97c); [StartupIntros](https://startupintros.com/orgs/aqua-voice); [PitchBook](https://pitchbook.com/profiles/company/502998-22).

**Willow Voice (YC)**

- $4.2M seed led by BoxGroup, with Goodwater, Burst Capital and Liquid 2 (dated Aug 2026 by Dealroom). The founder, Guo, describes the goal as a voice interface across apps — [Dealroom](https://dealroom.co/news/146403-willow-voice-raises-4-2m-seed-to-turn-voice-into-a-computer-interface/); [The SaaS News](https://www.thesaasnews.com/news/willow-voice-raises-4-2m-seed/). TechBuzz reports $4.5M including YC, plus an iOS voice keyboard launch — [TechBuzz](https://www.techbuzz.ai/articles/y-combinator-s-willow-launches-ai-voice-keyboard-for-ios).
- OS: Mac, Windows, iPhone; Android is waitlisted. Cloud models ("Frontier Mini" on free, "Frontier Pro" on paid). The home page claims an offline mode, but the platforms and plans are unverified. Pro $12/user/mo; Business $28. Features: auto-learning dictionary, "Willow Scribe" (drafting from intent), zero retention on Business — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Willow claims "98%+ accuracy and ~200ms latency" (vendor claim, unverified) — [search summary of willowvoice.com blog](https://willowvoice.com/blog/ai-voice-dictation-coding-speed).

**Superwhisper (superultra inc.)**

- OS: Mac, Windows, iOS, Android. Windows version officially launched Dec 2025 — [AlternativeTo news](https://alternativeto.net/news/2025/12/ai-powered-transcription-tool-superwhisper-has-officially-launched-a-windows-version). Supports Windows 10/11 on x64 and ARM — [GitHub download page](https://github.com/superultrainc/superwhisper-download).
- Free plan: unlimited dictation with local Whisper models, custom vocabulary, text replacements, and two modes without AI processing. Cloud models and larger local models require Pro. Pro $8.49/mo, $84.99/yr, or $249.99 lifetime, with one license covering all Macs, Windows PCs and phones — [Superwhisper docs, via search summary](https://superwhisper.com/docs/billing/plans.md). An unverified claim that the lifetime price rose to about $849 — [BossAI](https://bossai.tech/blog/superwhisper-pricing).
- Third-party guides say the Windows version "is not yet as good as the Mac version", and that Mac also runs Parakeet — [search summary, multiple blogs](https://spokenly.app/blog/superwhisper-for-windows).
- The only app with documented coding-agent plugins (Claude Code, OpenCode, Codex, Cursor, and others), offering voice answers, approvals and done notices. These are macOS-only — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Superwhisper claims Karpathy's original "vibe coding" description involved him talking to Cursor via Superwhisper (vendor framing) — [superwhisper.com/vibe-coding](https://superwhisper.com/vibe-coding).

**Typeless**

- Founded by Huang Song (Stanford alumnus) and backed by the StartX accelerator. Funding is not public; one listing shows an inconsistent "$30M raised" — [EveryDev](https://www.everydev.ai/developers/typeless); [Typeless About](https://www.typeless.com/about).
- OS: Mac, Windows, Linux (unverified), iOS, Android. Cloud processing with zero data retention claimed. Pro $12/member/mo yearly or $30 monthly; Ultra $200. Features: filler removal, per-app tone, "Ask anything" on selected text, Translate. Aimed at prose writers — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

**Monologue (Every)**

- Built by Naveen Naidu at Every (the media/software company). Pro $15/mo or $144/yr, and included with an Every subscription. Free trial of 1,000 words and 10 notes — [monologue.to/pricing](https://www.monologue.to/pricing); [Every launch post](https://every.to/on-every/introducing-monologue-effortless-voice-dictation).
- Offers local transcription models on Mac only ("no connection required"). Smart formatting and sync still need the cloud, and iOS/Watch have no local mode — [monologue.to](https://www.monologue.to/); [review summary](https://weesperneonflow.ai/en/blog/2026-08-20-monologue-review-every-dictation-app-2026/). Reportedly launched its own model "mono-1" in Sept 2026 — [tooldirectory.ai](https://tooldirectory.ai/tools/monologue). There is also an iOS app — [Every](https://every.to/on-every/introducing-monologue-for-ios).

**Spokenly**

- OS: Mac, Windows, Linux, iOS, Android. Free unlimited local Whisper and Parakeet; cloud via your own API keys; a "local-only mode blocks network requests". Local+ $39 one-time; Pro $12/mo or $144/yr (adds AI cleanup instructions). Meeting recording on Mac without a bot. Aimed at budget developers on Linux/Windows — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

**Voibe**

- OS: Mac and Windows. On-device mode or zero-retention cloud mode. 30-day trial with no free plan; Dictation about $7.42/mo or $74.25/yr (Black Friday price); Work $14.25/mo, which adds bot-free meeting notes. Aimed at privacy-minded professionals — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

**VoiceInk**

- Mac only (macOS 15+), with iOS also listed. Local models work offline; cloud is recommended on Intel Macs. One-time pricing: $25 / $39 / $49 for 1 / 2 / 3 Macs. Features: custom words, Smart Replace, Smart Modes, context awareness. Aimed at subscription-averse Mac developers — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

**MacWhisper (Jordi Bruin / Good Snooze)**

- Sold as a Gumroad version (one-time Pro about €59-64) and a separate Mac App Store version (Pro lifetime about $89.99, plus subscriptions). Primarily a file and recording transcription tool; my sources did not confirm system-wide dictation — [Voibe pricing review](https://www.getvoibe.com/resources/macwhisper-pricing/); [Voicy](https://usevoicy.com/blog/macwhisper-pricing/); [Voibe review](https://www.getvoibe.com/resources/macwhisper-review/).

**Utter**

- Mac and iPhone. On-device models (Apple silicon), your own API keys, or hosted Pro at $5/mo yearly or $6.99 monthly — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

**Letterly**

- Voice note-to-polished-text app. Pricing sources conflict: about $9/mo vs $19.99/mo, and free tier vs no free plan — [G2](https://www.g2.com/products/letterly/pricing); [Capterra](https://www.capterra.com/p/10016164/Letterly/); [SaaSworthy](https://www.saasworthy.com/product/letterly-app/pricing).

**Open-source / freemium local challengers (relevant to the Windows/NVIDIA niche)**

- Handy: Windows, macOS, Linux; fully local (Whisper Small/Medium/Turbo/Large and Parakeet V3, Silero VAD); MIT licence, free, no account or word cap — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- OpenWhispr: macOS, Windows, Linux; local Whisper/Parakeet plus optional bring-your-own-key or hosted cloud. Free unlimited local; Pro $80/yr. Voice assistant hotkey, MCP server, meeting notes with local diarization — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Fireflies Talk: free hold-a-key dictation for Fireflies users, 90+ languages; local vs cloud not stated — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- Yaps is another third-party Windows dictation app in roundups — [Yaps blog](https://www.yaps.ai/blog/best-dictation-software-windows).

**Dragon Professional (Nuance / Microsoft)**

- Dragon Professional v16 is Windows-only, about $699 at retailers (CDW $677.99 on Oct 20, 2026). Nuance does not publish list prices, and Legal/Anywhere/Medical editions are quote-only — [Staples](https://www.staples.com/nuance-dragon-professional-v16-for-1-user-windows-download-sn-dp09a-g00-16-0/product_24581655); [CDW](https://www.cdw.com/product/dragon-professional-v.-16-license-1-user/7771854); [Voibe Dragon pricing](https://www.getvoibe.com/resources/dragon-pricing/).
- A third-party pricing page says no new Dragon desktop product was released between 2024 and 2026 — [search summary, Voibe/Lumevoice](https://lumevoice.com/blog/dragon-pricing/). Its remaining stronghold is medical/legal (Dragon Medical One / Dragon Copilot in healthcare). I found no source confirming any discontinuation of Dragon desktop.

**Talon Voice (Ryan Hileman)**

- Hands-free computer control and coding (commands, not just dictation). Runs on macOS, Windows and Linux (X11); free public version. The beta, now "Talon+", needs Patreon support (about $25/mo reported) and includes newer on-device Conformer speech models (Conformer D/D2, 2025-2026) — [talonvoice.com](https://talonvoice.com); [Talon changelog, Talon 1.0 Sep 20 2026](https://talonvoice.com/dl/latest/changelog.html); [talonwiki](https://www.github.com/Samikay/talonwiki/blob/main/beta_talon.md); [stork.ai review](https://www.stork.ai/en/talon-voice).
- Third-party reports say X11 support may be removed from public releases and there are no Wayland plans (unsettled) — [stork.ai](https://www.stork.ai/en/talon-voice).
- Talon is the accessibility/RSI and hands-free-coding standard — [Blake Watson](https://blakewatson.com/journal/speaking-in-code-hands-free-input-with-talon/).

**Built-in voice in coding tools**

- Claude Code, Codex and Cursor all launched voice modes in 2026 — [LeadDev](https://leaddev.com/technical-direction/engineers-are-coding-out-loud). Claude Code's /voice is input-only and streams audio to Anthropic. Cursor, Antigravity and Codex can also speak updates aloud — [The New Stack](https://thenewstack.io/cursor-antigravity-voice-agents/); [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

### Inferences

- Pricing has converged on about $12/month (Wispr, Aqua, Willow, Typeless, Spokenly Pro, Monologue annual) for cloud dictation with LLM cleanup. Local-first apps compete on one-time pricing ($25-$250) or are free/open source.
- LLM post-processing (filler removal, formatting, tone per app) and context awareness (reading on-screen text, coding identifiers) are now the standard differentiators. Raw transcription quality alone is commoditised, given Whisper and Parakeet are free.
- On Windows, users who want local processing plus LLM cleanup have only a few products. Superwhisper's Windows version lags its Mac version, and Handy and OpenWhispr are open source without heavy polish. None of the sources I found market explicitly to NVIDIA RTX/CUDA users, and none of the polished products clearly target local LLM cleanup on a discrete GPU.

### Gaps

- Founders of Wispr (believed to be Tanay Kothari and Sahaj Garg) and Aqua Voice (YC) were not confirmed in fetched sources.
- Wispr's current user/ARR numbers are not in the 2026 TechCrunch article.
- Whether any commercial Windows app uses CUDA/TensorRT acceleration on NVIDIA GPUs was not found.
- Voibe and Spokenly company backgrounds and funding were not found.
- I could not confirm that MacWhisper has system-wide dictation, or Letterly's exact current pricing.
- Most feature details come from one aggregator (Agentpedia, Nov 26 2026), which compiled vendor pages without hands-on testing.

## Q2. OS built-ins: Windows Voice Typing, Voice Access, macOS Dictation, mobile keyboards, Linux

### Takeaway

Windows Voice Typing (Win+H) needs cloud "online speech recognition". On-device LLM-style cleanup ("Fluid dictation", using Phi Silica) exists only on Copilot+ PCs and only for English. That leaves a typical RTX desktop, which is not a Copilot+ PC, without a polished local option. macOS processes dictation on-device on Apple silicon for many languages. Gboard has offered offline recognition on Pixel since 2019. Linux has no built-in system-wide dictation; it relies on third-party tools.

### Cited Findings

- **Windows Voice Typing (Win+H):** requires online speech recognition, so it needs an internet connection. With online speech recognition turned off, only device-based features such as Narrator remain — [Microsoft privacy doc](https://support.microsoft.com/windows/speech-voice-activation-inking-typing-and-privacy-149e0e60-7c93-dedd-a0d8-5731b71a4fef); [Techlicious](https://techlicious.com/tip/how-to-use-windows-speech-to-text). Secondary sources say it supports about 46 languages, unconfirmed against Microsoft's own list — [search summary, DigitalCitizen/others](https://www.digitalcitizen.life/voice-typing-windows-11/). Users report Win+H sometimes doing nothing — [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/5652137/how-to-turn-on-speech-to-text-windows-key-h-does-n).
- **Voice Access Fluid dictation:** a Copilot+ PC feature that "automatically corrects grammar, punctuation, and filler words as you speak". It runs on on-device small language models; the Phi Silica model auto-downloads. It is available in all English locales only, on by default, disabled in password/PIN fields, and "revert"/"undo that" restore the original wording — [Microsoft Support: Fluid dictation](https://support.microsoft.com/en-US/accessibility/windows/voice-access/fluid-dictation). It was announced in preview at Ignite 2025, and Microsoft says it also works with Win+H voice typing using local on-device models — [Microsoft Tech Community, Ignite 2025](https://techcommunity.microsoft.com/blog/windows-itpro-blog/evolving-windows-new-copilot-and-ai-experiences-at-ignite-2025/4469466); [Voice access update history](https://support.microsoft.com/en-gb/accessibility/windows/voice-access/history-of-voice-access-updates).
- **macOS Dictation:** "On a Mac with Apple silicon, dictation requests are processed on your device in many languages — no internet connection is required". Intel Macs and unsupported languages send audio to Apple. Dictation in search boxes is server-based. It stops after 30 s of silence — [Apple Support](https://support.apple.com/guide/mac-help/use-dictation-mh40584/14.0/mac/14.0). Language counts in secondary sources vary from about 50 overall to 34 on macOS 27, and on-device SpeechTranscriber may support about 10 languages on macOS 26 — [Spokenly guide](https://spokenly.app/blog/how-to-use-dictation-on-mac); [Suprflow](https://suprflow.app/guides/dictate-in-every-language-on-mac); [Notey](https://noteymeet.com/guides/transcription-languages-mac).
- A newer on-device model is mentioned for macOS 27 on M3+ Macs with 12GB+ RAM. Apple Dictation had the lowest score (34.5%) in Aqua's Voice Arena, and it has no developer dictionary — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026). A review claims an undocumented cloud fallback exists (unverified) — [Voibe Apple Dictation review](https://www.getvoibe.com/resources/apple-dictation-review/).
- **Gboard (Android):** an on-device neural speech recognizer launched in March 2019 for Pixel phones (American English first), via "Faster voice typing" — [TechCrunch 2019](https://techcrunch.com/2019/03/12/googles-new-voice-recognition-system-works-instantly-and-offline-if-you-have-a-pixel); [VentureBeat](https://venturebeat.com/ai/gboard-on-pixel-phones-now-uses-an-on-device-neural-network-for-speech-input). A newer Gboard "Rambler" voice input feature (AI-cleaned dictation) lists about 12 languages, requires Pixel 11 series per Google's page, and offline works "with limited features" — [Google Gboard Help](https://support.google.com/gboard/answer/17468539?hl=en); [Android Authority](https://androidauthority.com/google-gboard-ai-dictation-965083).
- **Linux:** the cross-platform local options that do support Linux are third-party: Handy, OpenWhispr, Spokenly, Talon (X11) and possibly Typeless — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026); [talonvoice.com](https://talonvoice.com).
- **Windows TTS built-ins:** Narrator offers offline natural voices system-wide; Edge Read Aloud covers web pages only (Ctrl+Shift+U) — [aivoicelab guide](https://aivoicelab.com/blog/windows-text-to-speech-guide).

### Inferences

- Microsoft's on-device dictation-with-cleanup is tied to Copilot+ NPUs, plus Phi Silica, plus English. A user with an RTX 5070 desktop is likely excluded, since such desktops are generally not Copilot+ certified. They are left with cloud Win+H or third-party tools. This is the clearest platform gap for a local Windows/NVIDIA tool.
- Apple users get decent free on-device dictation, which partly explains why the paid Mac apps compete on LLM cleanup and context rather than on privacy alone.

### Gaps

- I did not find an official Microsoft list of Win+H languages, or Microsoft accuracy figures.
- I did not confirm whether Fluid dictation in Win+H has rolled out generally outside Voice Access as of Dec 2026.
- I did not research GNOME/KDE native features or Linux tools like nerd-dictation / Speech Note in detail. I found no source showing a built-in Linux desktop dictation feature.
- iOS keyboard dictation on-device specifics were not separately researched (it presumably mirrors macOS).

## Q3. Market trends, user complaints, underserved segments

### Takeaway

"AI dictation" boomed in 2025-2026, driven by prompting LLMs and coding agents by voice: Wispr went from an $81M total raise to a $2B valuation in about 10 months. The main complaints are about privacy in cloud apps (screen context capture), subscription fatigue, resource-heavy Electron clients, and weaker Windows builds. Free or cheap local tools are now an acknowledged competitive threat.

### Cited Findings

- Claude Code, Codex and Cursor all launched voice modes in 2026, and engineers are "coding out loud" — [LeadDev](https://leaddev.com/technical-direction/engineers-are-coding-out-loud). Vendors build marketing around vibe coding — [Wispr vibe coding](https://wisprflow.ai/vibe-coding); [Superwhisper voice coding](https://superwhisper.com/voice-coding); [Addy Osmani, Speech-to-Code](https://addyo.substack.com/p/speech-to-code-vibe-coding-with-voice); [AssemblyAI](https://assemblyai.com/blog/voice-coding-dictate-to-coding-agents). I found no independent survey data on developer voice adoption; the "boom" evidence is funding plus vendor claims.
- TechCrunch notes increased competition, and "developers offering free or lower-priced tools to prosumers" — [TechCrunch Aug 2026](https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/). Wispr users reported a dictation quality dip before the Canto model — [same](https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/).
- Product Hunt ran 2025 "Orbit Awards" for AI dictation apps, a sign the category is crowded — [Product Hunt](https://www.producthunt.com/p/producthunt/meet-the-winners-of-the-2025-orbit-awards-for-ai-dictation-apps).
- **Wispr privacy controversy:** reviews cite viral Reddit threads claiming the context feature took screenshots of the active window and sent them to the cloud. Wispr now says Flow "works from text and does not take screenshots", reading text near the cursor via accessibility APIs. Critics say it still lacks a clear per-platform statement — [Voibe review](https://www.getvoibe.com/resources/wispr-flow-review/); [Kintal](https://kintal.co/thinking/what-wispr-flow-actually-does); [eesel](https://www.eesel.ai/blog/wispr-flow-review).
- **Wispr resource and Windows complaints:** about 800 MB idle RAM and 8%+ idle CPU reported. The Windows build is Electron-based and "demonstrably less stable", with reports of it freezing the target app. It re-adds itself to login items and sends traffic while idle; the company called the login behaviour a bug and the traffic performance metrics. It is cloud-only and needs internet — [Letterly blog](https://letterly.app/blog/wispr-flow-review/); [MetaWhisp](https://metawhisp.com/blog/wispr-flow-review/); [Laxis](https://www.laxis.com/blog/wispr-flow/); [BossAI](https://bossai.tech/blog/wispr-flow-review). (These are mostly competitor/affiliate blogs, so treat them with caution.)
- Superwhisper's Windows version lags its Mac version — [Spokenly blog](https://spokenly.app/blog/superwhisper-for-windows). Superwhisper's agent plugins are macOS only — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).
- In roundups, only Handy, VoiceInk, Superwhisper free, Spokenly local-only and OpenWhispr local keep audio on-device. Cloud apps rely on vendor retention and certification claims — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026).

### Inferences

- Underserved segments:
  1. Windows desktop users with NVIDIA GPUs (not Copilot+) who want fully local STT plus local LLM cleanup at Wispr-level polish.
  2. Privacy and regulated users who distrust cloud context capture.
  3. Subscription-averse users; one-time-price apps (VoiceInk, Superwhisper lifetime, Spokenly Local+) are mostly Mac-centric.
  4. Linux users.
- Commercial leaders are moving "beyond dictation" (meeting notes, agents, hardware). That leaves a pure, fast, local, keyboard-replacement tool to open-source and indie developers.

### Gaps

- No first-hand Reddit/HN threads were fetched; complaint evidence is second-hand from review blogs, many run by competitors.
- No market-size data or user surveys for the category were found.

## Q4. Commercial products combining system-wide TTS (read selection aloud) with STT

### Takeaway

I found almost no mainstream dictation product that also reads selected text aloud system-wide. TTS and STT remain separate categories. Speechify is the main crossover (read-aloud plus voice typing), and coding agents (Cursor, Codex, Antigravity) speak responses only inside their own tool. A combined local STT+TTS tool is therefore largely uncontested.

### Cited Findings

- Speechify offers read-aloud plus voice typing and AI tools on Windows, Mac, mobile and web, with a free plan and paid tiers listed at $29/mo or $139/yr — [Speechly blog, via search summary](https://speechlyapp.com/blog/best-text-to-speech-software-for-windows/).
- Speechly (Windows) reads selected text in any app with Alt+R. NaturalReader desktop is free with its free voices — [Speechly blog](https://speechlyapp.com/blog/best-text-to-speech-software-for-windows/).
- Open-source system-wide read-selection tools on Windows include SpeakSelection (built-in SAPI) and speak-selection (uses edge-tts, an unofficial, undocumented online Microsoft service) — [GitHub SpeakSelection-Windows](https://github.com/vishnunuk/SpeakSelection-Windows); [GitHub speak-selection](https://github.com/AlexisDx13/speak-selection); [GitHub read-aloud-windows](https://github.com/jwat1461/read-aloud-windows).
- Windows Narrator provides offline natural voices system-wide; Edge Read Aloud covers web pages only — [aivoicelab](https://aivoicelab.com/blog/windows-text-to-speech-guide).
- Superwhisper's macOS agent plugins support "voice answers" for coding agents. Cursor, Antigravity and Codex users can "hear updates aloud"; Claude Code voice is input-only — [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026); [The New Stack](https://thenewstack.io/cursor-antigravity-voice-agents/).

### Inferences

- Integrated, local, system-wide STT plus read-selection TTS, using modern neural voices running on the GPU, does not appear to be offered by any major commercial dictation vendor. It would be a differentiator, especially for accessibility users and for listening to LLM responses.

### Gaps

- I did not verify whether Wispr, Aqua, Willow or Typeless have any read-aloud feature; nothing surfaced in searches.
- I did not verify Speechify's voice typing on the Windows desktop specifically (vs browser extension), or whether it processes locally (likely cloud).

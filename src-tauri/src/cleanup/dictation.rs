//! Cleanup in the main dictation shortcut. When a recording starts, the
//! engine decides whether this dictation will be cleaned ([`should_clean`])
//! and, if so, starts the server then, so a cold start overlaps the speech.
//! When it stops, the transcript is sent with the benchmarked prompt, any
//! stretch the reply changed gets the transcript's words back ([`repair`]),
//! and the result is pasted if [`accept_cleanup`] passes it. Anything else (no server
//! in time, a failed request, a rejected reply) pastes the transcript as it
//! was and raises one `CleanupSkipped` warning: a dictation is never lost or
//! held up for long. A server that failed to start isn't tried again for a
//! while (`START_RETRY_AFTER`); meanwhile dictations paste without cleanup.

use super::guard::accept_cleanup;
use super::prompt::cleanup_system_prompt;
use super::repair::repair;
use super::{lock, CleanupEngine, CleanupError, CleanupSession};
use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::settings::{
    get_settings, AppSettings, PostProcessApiFormat, PostProcessProvider, LOCAL_BUILTIN_PROVIDER_ID,
};
use std::future::Future;
use std::time::Duration;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};

/// The part of the cleanup deadline for a server still starting: a cold
/// start took 2.6 s on the RTX 5070 laptop (device listing, load, health,
/// warm-up), and it begins when the recording does, so only a dictation
/// shorter than that waits for it.
pub const CLEANUP_WAIT: Duration = Duration::from_secs(3);
/// The part that grows with the transcript: about 1.5 times the slowest
/// measured rate, 5.2 ms per character (a 1,194-character transcript took
/// 6.2 s while the GPU was busy; 1,400-character ones 3.1 to 3.5 s; the
/// fixtures, 26 to 77 characters, 78 to 285 ms).
pub const CLEANUP_PER_CHAR: Duration = Duration::from_millis(8);

/// Longer transcripts are pasted as they are, without a notice: cleaning one
/// would hold the paste for many seconds, and its reply must fit the
/// server's output limit (`--n-predict`, `server::server_args`). 1,500
/// characters is about two minutes of speech and 3 to 5 s of cleanup on the
/// RTX 5070 laptop.
pub const MAX_CLEANUP_CHARS: usize = 1500;

/// The most the cleanup pass may add between release and paste for a
/// transcript of `chars` characters: waiting for a server still starting
/// plus the request. Past it, the transcript is pasted as it is. At most
/// 15 s (1,500 characters, about two minutes of speech); a warm server
/// answers a short dictation in about 140 ms.
pub fn cleanup_timeout(chars: usize) -> Duration {
    CLEANUP_WAIT + CLEANUP_PER_CHAR * chars.min(MAX_CLEANUP_CHARS) as u32
}

/// Whether this dictation gets the cleanup pass: the user wants it, both
/// assets are on disk (`engine_ready`; a missing download is fetched in the
/// background instead) and the server would run on a GPU (`on_gpu`; cleanup
/// never runs on the CPU).
pub fn should_clean(settings: &AppSettings, engine_ready: bool, on_gpu: bool) -> bool {
    settings.cleanup_enabled && engine_ready && on_gpu
}

/// What a recording's start decided.
pub(crate) enum Prepared {
    /// No cleanup for this dictation.
    Off,
    /// Cleanup was expected: the server's session (held until the request is
    /// done, so the server can't idle out under a long dictation), or why
    /// there is none.
    Expected(Result<CleanupSession, CleanupError>),
}

/// What the cleanup pass did with a transcript.
#[derive(Debug, PartialEq, Eq)]
pub enum DictationCleanup {
    /// No cleanup and nothing for the dictation to report (not expected, or
    /// reported by the Cleanup source); the transcript goes out as it is.
    Off,
    Cleaned(String),
    /// Expected but not done, and why; the transcript goes out as it is.
    Skipped(String),
}

impl DictationCleanup {
    /// Puts a cleaned text in place of the transcript (and in
    /// `cleaned_text`, for history). Returns the notice for a skipped pass.
    pub fn apply(
        self,
        final_text: &mut String,
        cleaned_text: &mut Option<String>,
    ) -> Option<Notice> {
        match self {
            Self::Off => None,
            Self::Cleaned(text) => {
                *cleaned_text = Some(text.clone());
                *final_text = text;
                None
            }
            Self::Skipped(reason) => {
                log::warn!("Cleanup skipped ({reason}); pasting the transcript as it was");
                Some(
                    Notice::new(NoticeCode::CleanupSkipped, NoticeSource::Dictation)
                        .with_detail(reason),
                )
            }
        }
    }
}

/// The main shortcut's recording started: decide on cleanup and, if it is
/// expected, start the server in the background. A later start replaces this
/// one's pending result (dropping a session it holds).
pub fn on_recording_start(app: &AppHandle) {
    let Some(engine) = app.try_state::<CleanupEngine>() else {
        return;
    };
    let engine = engine.inner().clone();
    let task = {
        let (engine, app) = (engine.clone(), app.clone());
        tauri::async_runtime::spawn(async move { engine.prepare(&app).await })
    };
    let older = lock(&engine.shared.pending).replace(task);
    drop(older);
}

/// The recording was cancelled: drop its pending start, so a session it
/// holds doesn't keep the server from idling out.
pub fn on_cancel(app: &AppHandle) {
    if let Some(engine) = app.try_state::<CleanupEngine>() {
        let pending = lock(&engine.shared.pending).take();
        drop(pending);
    }
}

/// The cleanup a stopped recording carries to its transcript. Take it when
/// the shortcut is released, before the next recording can start.
pub struct CleanupTicket(Option<JoinHandle<Prepared>>);

/// Takes the pending start of the recording that just stopped.
pub fn take_ticket(app: &AppHandle) -> CleanupTicket {
    CleanupTicket(
        app.try_state::<CleanupEngine>()
            .and_then(|engine| lock(&engine.shared.pending).take()),
    )
}

impl CleanupTicket {
    /// Cleans `raw` if this dictation expected it, within
    /// [`cleanup_timeout`] of now.
    pub async fn clean(self, app: &AppHandle, raw: &str) -> DictationCleanup {
        let Some(task) = self.0 else {
            return DictationCleanup::Off;
        };
        let model = get_settings(app)
            .post_process_models
            .get(LOCAL_BUILTIN_PROVIDER_ID)
            .cloned()
            .unwrap_or_default();
        let prepared = async move {
            task.await.unwrap_or_else(|e| {
                log::error!("The cleanup start task failed: {e}");
                Prepared::Off
            })
        };
        let timeout = cleanup_timeout(raw.chars().count());
        clean_with(prepared, raw, &model, timeout).await
    }
}

impl CleanupEngine {
    /// Decides whether this dictation gets cleanup and, if so, starts the
    /// server. Runs off the shortcut's thread: the checks read files and may
    /// ask the transcription engine for its devices.
    async fn prepare(&self, app: &AppHandle) -> Prepared {
        let settings = get_settings(app);
        if !settings.cleanup_enabled {
            return Prepared::Off;
        }
        let ready = self.is_ready(app);
        let on_gpu = self.on_gpu(app).await;
        if !should_clean(&settings, ready, on_gpu) {
            log::debug!(
                "No cleanup for this dictation (assets ready: {ready}, on a GPU: {on_gpu})"
            );
            return Prepared::Off;
        }
        if !self.start_allowed() {
            log::debug!("No cleanup for this dictation: the server failed to start recently");
            return Prepared::Off;
        }
        Prepared::Expected(self.ensure_running(app).await)
    }
}

/// Waits for `prepared` and, with a session, cleans `raw`, all within
/// `timeout`. A blank or over-long transcript is not sent, and doesn't wait
/// for the server. A server that couldn't start adds no notice here: the
/// Cleanup source already reports a failed start or download, and no GPU is
/// by design.
pub(crate) async fn clean_with(
    prepared: impl Future<Output = Prepared>,
    raw: &str,
    model: &str,
    timeout: Duration,
) -> DictationCleanup {
    if raw.trim().is_empty() {
        return DictationCleanup::Off;
    }
    let chars = raw.chars().count();
    if chars > MAX_CLEANUP_CHARS {
        log::info!("No cleanup for a {chars}-character transcript (limit {MAX_CLEANUP_CHARS})");
        return DictationCleanup::Off;
    }
    let work = async {
        let session = match prepared.await {
            Prepared::Off => return DictationCleanup::Off,
            Prepared::Expected(Err(e)) => {
                log::info!("No cleanup for this dictation: {e}");
                return DictationCleanup::Off;
            }
            Prepared::Expected(Ok(session)) => session,
        };
        match request(&session, raw, model)
            .await
            .map(|reply| repair(raw, &reply))
        {
            Ok((cleaned, restored)) if accept_cleanup(raw, &cleaned) => {
                if restored > 0 {
                    log::info!("Cleanup: put the transcript's words back in {restored} place(s)");
                }
                DictationCleanup::Cleaned(cleaned)
            }
            Ok(_) => DictationCleanup::Skipped(
                "the reply didn't look like a cleanup of the transcript".to_string(),
            ),
            Err(e) => DictationCleanup::Skipped(e),
        }
        // The session drops here, after the request.
    };
    tokio::time::timeout(timeout, work)
        .await
        .unwrap_or_else(|_| {
            DictationCleanup::Skipped(format!("no cleaned text within {} ms", timeout.as_millis()))
        })
}

/// One cleanup request: the benchmarked system prompt, the transcript as the
/// user message, plain text back (no `response_format`), trimmed.
async fn request(session: &CleanupSession, raw: &str, model: &str) -> Result<String, String> {
    let provider = PostProcessProvider {
        id: LOCAL_BUILTIN_PROVIDER_ID.to_string(),
        label: String::new(),
        base_url: session.base_url.clone(),
        allow_base_url_edit: false,
        models_endpoint: None,
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    };
    let reply = crate::llm_client::send_chat_completion_with_schema(
        &provider,
        session.api_key.clone(),
        model,
        raw.to_string(),
        Some(cleanup_system_prompt().to_string()),
        None,
        false,
    )
    .await?;
    reply
        .map(|text| text.trim().to_string())
        .ok_or_else(|| "the cleanup server sent no text".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    fn session(base_url: &str) -> CleanupSession {
        CleanupSession {
            base_url: base_url.to_string(),
            api_key: "key".to_string(),
            _lease: CleanupEngine::new().lease(),
        }
    }

    fn expected(base_url: &str) -> impl Future<Output = Prepared> {
        std::future::ready(Prepared::Expected(Ok(session(base_url))))
    }

    /// A port nothing listens on.
    fn closed_port_url() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        format!("http://127.0.0.1:{port}/v1")
    }

    /// Answers one request with a chat completion whose content is `reply`,
    /// and returns the request it got ("" if none came within 10 s).
    fn serve_once(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => return String::new(),
                }
            };
            stream.set_nonblocking(false).unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 8192];
            // Headers and the (small) body arrive in a few reads.
            loop {
                let n = stream.read(&mut buf).unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end]
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let body = serde_json::json!({
                "choices": [{ "message": { "content": reply }, "finish_reason": "stop" }]
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (url, handle)
    }

    fn run(
        prepared: impl Future<Output = Prepared>,
        raw: &str,
        timeout: Duration,
    ) -> DictationCleanup {
        tauri::async_runtime::block_on(clean_with(prepared, raw, "model", timeout))
    }

    #[test]
    fn cleanup_needs_the_setting_the_assets_and_a_gpu() {
        let mut settings = get_default_settings();
        for enabled in [true, false] {
            settings.cleanup_enabled = enabled;
            for ready in [true, false] {
                for on_gpu in [true, false] {
                    assert_eq!(
                        should_clean(&settings, ready, on_gpu),
                        enabled && ready && on_gpu,
                        "enabled {enabled}, ready {ready}, on_gpu {on_gpu}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_dictation_without_cleanup_is_left_alone() {
        let raw = "um so I think we should go";
        assert_eq!(
            run(
                std::future::ready(Prepared::Off),
                raw,
                Duration::from_secs(1)
            ),
            DictationCleanup::Off
        );
        let (mut text, mut cleaned) = (raw.to_string(), None);
        assert_eq!(DictationCleanup::Off.apply(&mut text, &mut cleaned), None);
        assert_eq!((text.as_str(), cleaned), (raw, None));
    }

    #[test]
    fn a_cleaned_reply_replaces_the_transcript() {
        let (url, server) = serve_once("  So I think we should go.\n");
        let raw = "um so I think we should go";
        let result = run(expected(&url), raw, Duration::from_secs(5));
        assert_eq!(
            result,
            DictationCleanup::Cleaned("So I think we should go.".to_string())
        );

        let request = server.join().unwrap();
        assert!(
            request.contains("authorization: Bearer key")
                || request.contains("Authorization: Bearer key"),
            "{request}"
        );
        let body: serde_json::Value =
            serde_json::from_str(&request[request.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], cleanup_system_prompt());
        assert_eq!(body["messages"][1]["role"], "user");
        assert_eq!(body["messages"][1]["content"], raw);
        assert!(body.get("response_format").is_none(), "{body}");

        let (mut text, mut history) = (raw.to_string(), None);
        assert_eq!(result.apply(&mut text, &mut history), None);
        assert_eq!(text, "So I think we should go.");
        assert_eq!(history.as_deref(), Some("So I think we should go."));
    }

    #[test]
    fn a_reply_the_guard_rejects_is_skipped() {
        let (url, server) = serve_once("Go.");
        let result = run(
            expected(&url),
            "um so I think we should go",
            Duration::from_secs(5),
        );
        server.join().unwrap();
        assert!(matches!(result, DictationCleanup::Skipped(_)), "{result:?}");
    }

    /// Words the speaker didn't say are dropped before the guard looks, so an
    /// assistant's preface goes and the cleanup stays.
    #[test]
    fn a_preface_is_dropped_and_the_cleanup_kept() {
        let (url, server) = serve_once("Sure! Here is the cleaned text: So I think we should go.");
        let result = run(
            expected(&url),
            "um so I think we should go",
            Duration::from_secs(5),
        );
        server.join().unwrap();
        assert!(
            matches!(&result, DictationCleanup::Cleaned(text) if text == "So I think we should go."),
            "{result:?}"
        );
    }

    /// Review focus: an unreachable engine never costs the dictation, and the
    /// raw text comes back well within the timeout.
    #[test]
    fn an_unreachable_engine_pastes_the_transcript_in_time() {
        let raw = "um so I think we should go";
        let timeout = Duration::from_millis(500);
        let started = Instant::now();
        let result = run(expected(&closed_port_url()), raw, timeout);
        assert!(started.elapsed() < timeout + Duration::from_millis(200));
        assert!(matches!(result, DictationCleanup::Skipped(_)), "{result:?}");

        let (mut text, mut cleaned) = (raw.to_string(), None);
        let notice = result.apply(&mut text, &mut cleaned).unwrap();
        assert_eq!(text, raw);
        assert_eq!(cleaned, None);
        assert_eq!(notice.code, NoticeCode::CleanupSkipped);
        assert_eq!(notice.source, NoticeSource::Dictation);
        assert!(notice.detail.is_some());
    }

    /// A server that takes the request and never answers is cut off at the
    /// timeout.
    #[test]
    fn a_hung_engine_is_cut_off_at_the_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let _hold = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(5));
            drop(stream);
        });
        let timeout = Duration::from_millis(300);
        let started = Instant::now();
        let result = run(expected(&url), "um so I think we should go", timeout);
        let took = started.elapsed();
        assert!(
            took >= timeout && took < timeout + Duration::from_millis(200),
            "{took:?}"
        );
        assert_eq!(
            result,
            DictationCleanup::Skipped("no cleaned text within 300 ms".to_string())
        );
    }

    /// A server still starting counts against the same timeout.
    #[test]
    fn a_server_still_starting_is_waited_for_only_until_the_timeout() {
        let never = std::future::pending::<Prepared>();
        let result = run(
            never,
            "um so I think we should go",
            Duration::from_millis(100),
        );
        assert!(matches!(result, DictationCleanup::Skipped(_)), "{result:?}");
    }

    /// A failed start or download is the Cleanup source's notice, and no GPU
    /// is by design: the dictation adds none of its own.
    #[test]
    fn a_failed_start_pastes_the_transcript_without_a_second_notice() {
        for error in [
            CleanupError::Start("out of memory".into()),
            CleanupError::Download("offline".into()),
            CleanupError::NoGpu,
            CleanupError::ShuttingDown,
        ] {
            let failed = std::future::ready(Prepared::Expected(Err(error)));
            assert_eq!(
                run(failed, "um so I think we should go", Duration::from_secs(1)),
                DictationCleanup::Off
            );
        }
    }

    /// Nothing to send, so nothing to wait for: a server still starting
    /// doesn't hold these up.
    #[test]
    fn blank_and_over_long_transcripts_do_not_wait_for_the_server() {
        let long = "word ".repeat(MAX_CLEANUP_CHARS / 5 + 1);
        for raw in ["  ", long.as_str()] {
            let started = Instant::now();
            let result = run(
                std::future::pending::<Prepared>(),
                raw,
                Duration::from_millis(500),
            );
            assert_eq!(result, DictationCleanup::Off);
            assert!(started.elapsed() < Duration::from_millis(100));
        }
    }

    #[test]
    fn blank_and_over_long_transcripts_are_not_sent() {
        // A closed port: sending would fail, so Off/Skipped here prove nothing
        // was sent.
        let url = closed_port_url();
        assert_eq!(
            run(expected(&url), "  ", Duration::from_secs(1)),
            DictationCleanup::Off
        );
        let long = "word ".repeat(MAX_CLEANUP_CHARS / 5 + 1);
        assert_eq!(
            run(expected(&url), &long, Duration::from_secs(1)),
            DictationCleanup::Off
        );
    }

    #[test]
    fn the_deadline_covers_a_cold_start_and_grows_with_the_transcript() {
        assert_eq!(cleanup_timeout(0), Duration::from_secs(3));
        assert_eq!(cleanup_timeout(100), Duration::from_millis(3800));
        assert_eq!(MAX_CLEANUP_CHARS, 1500);
        assert_eq!(cleanup_timeout(MAX_CLEANUP_CHARS), Duration::from_secs(15));
        assert_eq!(cleanup_timeout(10_000), cleanup_timeout(MAX_CLEANUP_CHARS));
    }

    /// On-device: the dictation path without the app around it. Starts the
    /// real server from verified assets (`start_with`, as `ensure_running`
    /// does), then sends each cleanup fixture through `clean_with` (request
    /// with the benchmarked prompt, the repair, then the guard), three rounds, and
    /// compares the outputs with the benchmark's. Run with
    /// `LOCAL_VOICE_DATA=<app data dir> LOCAL_VOICE_GPU=<transcription GPU name>
    ///  cargo test --lib cleanup_pipeline_on_device -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn cleanup_pipeline_on_device() {
        use crate::assets::ensure_in;
        use crate::cleanup::{CLEANUP_MODEL, LLAMA_SERVER};
        use std::path::PathBuf;

        let base = PathBuf::from(std::env::var("LOCAL_VOICE_DATA").expect("set LOCAL_VOICE_DATA"));
        let gpu = std::env::var("LOCAL_VOICE_GPU").ok();
        let server_dir = ensure_in(&base, &LLAMA_SERVER, |_, _| panic!("downloading"))
            .await
            .unwrap();
        let model = ensure_in(&base, &CLEANUP_MODEL, |_, _| panic!("downloading"))
            .await
            .unwrap();
        let log_path = base.join("cleanup").join("llama-server-pipeline.log");

        let engine = CleanupEngine::new();
        let started = Instant::now();
        let first = engine
            .start_with(&server_dir, &model, gpu.as_deref(), &log_path)
            .await
            .unwrap_or_else(|e| panic!("start failed: {e:?}"));
        println!(
            "cold start (device listing, start, health, warm-up): {} ms",
            started.elapsed().as_millis()
        );
        drop(first);

        let bench: serde_json::Value = serde_json::from_str(
            include_str!(
                "../../../docs/benchmarks/cleanup-results/qwen3-4b-instruct-2507-plain.json"
            )
            .trim_start_matches('\u{feff}'),
        )
        .unwrap();
        // What the app makes of the benchmark's output: repaired.
        let bench_output = |raw: &str| -> String {
            bench["fixtures"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["raw"] == raw)
                .map(|f| repair(raw, f["output"].as_str().unwrap()).0)
                .unwrap()
        };
        let fixtures: Vec<(&str, String)> = [
            ("en", include_str!("../../tests/fixtures/cleanup/en.jsonl")),
            ("es", include_str!("../../tests/fixtures/cleanup/es.jsonl")),
            (
                "mixed",
                include_str!("../../tests/fixtures/cleanup/mixed.jsonl"),
            ),
        ]
        .into_iter()
        .flat_map(|(lang, lines)| {
            lines
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(move |l| {
                    let v: serde_json::Value = serde_json::from_str(l).unwrap();
                    (lang, v["raw"].as_str().unwrap().to_string())
                })
        })
        .collect();
        assert_eq!(fixtures.len(), 60);
        // The fixtures whose benchmark output the guard accepts: the
        // pipeline must accept exactly these.
        let expected_cleaned: Vec<&str> = fixtures
            .iter()
            .map(|(_, raw)| raw.as_str())
            .filter(|raw| super::accept_cleanup(raw, &bench_output(raw)))
            .collect();

        let mut times = Vec::new();
        let (mut cleaned, mut same): (Vec<&str>, usize) = (Vec::new(), 0);
        for round in 0..3 {
            for (lang, raw) in &fixtures {
                let session = engine.running_session().expect("the server is up");
                let timed = Instant::now();
                let result = clean_with(
                    std::future::ready(Prepared::Expected(Ok(session))),
                    raw,
                    "qwen3-4b-instruct-2507",
                    cleanup_timeout(raw.chars().count()),
                )
                .await;
                let ms = timed.elapsed().as_millis();
                times.push(ms);
                if round == 0 {
                    let (verdict, text) = match &result {
                        DictationCleanup::Cleaned(text) => ("accepted", text.clone()),
                        DictationCleanup::Skipped(reason) => ("SKIPPED", reason.clone()),
                        DictationCleanup::Off => ("off", String::new()),
                    };
                    let matches = text == bench_output(raw);
                    if verdict == "accepted" {
                        cleaned.push(raw.as_str());
                    }
                    same += usize::from(matches);
                    println!(
                        "{lang} {ms:>4} ms {verdict} {} | {raw} => {text}",
                        if matches { "=bench" } else { "DIFFERS" }
                    );
                }
            }
        }
        times.sort_unstable();
        println!(
            "{} requests: p50 {} ms, p90 {} ms, max {} ms; round 1: {}/{} accepted by the guard \
             (expected {}), {same}/{} identical to the benchmark output",
            times.len(),
            times[times.len() / 2],
            times[times.len() * 9 / 10],
            times[times.len() - 1],
            cleaned.len(),
            fixtures.len(),
            expected_cleaned.len(),
            fixtures.len()
        );

        // Transcripts near the length limit, one per language (written for
        // this check: repeating the fixtures would read as repetitions to
        // remove): their replies must fit the server's output limit
        // (`--n-predict`) and pass the guard.
        let long_transcripts = [
            (
                "en",
                concat!(
                "um so I wanted to give everyone a quick update on where we are with the ",
                "migration project because I know there have been a lot of questions about it so ",
                "basically the the database part is done we moved all the customer records over ",
                "last weekend and uh the checks came back clean except for a few accounts in the ",
                "old billing system those ones had duplicate addresses and we're going to fix ",
                "them by hand this week the next step is the API layer and that's where things ",
                "get a bit more complicated because we have three different teams depending on it ",
                "I talked to Maria yesterday and she said her team can start testing on Monday if ",
                "we give them access to the staging environment by Friday so I think we should we ",
                "should prioritize that and get the credentials sorted out before anything else ",
                "uh the other thing is the budget we're about ten percent over what we planned ",
                "mostly because of the extra contractor hours in October I don't think it's a big ",
                "problem but I want to flag it now so nobody is surprised at the end of the ",
                "quarter if anyone has ideas on where we can save a bit please send them to me by ",
                "email and finally the launch date I know marketing wants the fifteenth but ",
                "honestly I think the twenty second is more realistic given everything that's ",
                "left let's talk about it in the meeting on Thursday and make a decision then ",
                "okay I think that's everything from me thanks everyone and let me know if you ",
                "have any questions",
            ),
            ),
            (
                "es",
                concat!(
                "eh bueno quería contarles cómo vamos con la mudanza de la oficina porque varias ",
                "personas me preguntaron esta semana o sea lo primero es que ya firmamos el ",
                "contrato del nuevo local y nos dan las llaves el primero del mes que viene el el ",
                "problema es que la empresa de mudanzas solo tiene disponible el sábado catorce ",
                "así que vamos a tener que organizar todo para ese día este les pido que cada uno ",
                "empaque sus cosas personales antes del viernes y que pongan su nombre en todas ",
                "las cajas los equipos de informática los va a llevar Javier con su equipo porque ",
                "hay que desconectar los servidores con cuidado eh también hablé con el dueño del ",
                "edificio y dice que el internet va a estar funcionando desde el lunes pero yo no ",
                "estoy tan seguro por si acaso vamos a dejar que la gente trabaje desde casa el ",
                "lunes y el martes hasta que confirmemos que todo anda bien otra cosa importante ",
                "es el estacionamiento hay solo veinte lugares así que vamos a hacer un sorteo la ",
                "semana que viene los que no consigan lugar pueden usar el garaje de la esquina y ",
                "la empresa paga la mitad ah y me olvidaba las plantas de la recepción las vamos ",
                "a llevar nosotros en el auto de Marcos y por último el presupuesto de la mudanza ",
                "quedó un poco más alto de lo que pensábamos pero Laura ya lo aprobó o sea que ",
                "por ese lado no hay problema bueno creo que eso es todo si tienen dudas me ",
                "escriben o me llaman cuando quieran gracias",
            ),
            ),
        ];
        let mut long_not_cleaned = Vec::new();
        for (lang, long) in long_transcripts {
            assert!(long.chars().count() <= MAX_CLEANUP_CHARS);
            let session = engine.running_session().expect("the server is up");
            let timed = Instant::now();
            let result = clean_with(
                std::future::ready(Prepared::Expected(Ok(session))),
                long,
                "qwen3-4b-instruct-2507",
                Duration::from_secs(60),
            )
            .await;
            println!(
                "{lang} {}-char transcript: {} ms (deadline {} ms), {}",
                long.chars().count(),
                timed.elapsed().as_millis(),
                cleanup_timeout(long.chars().count()).as_millis(),
                match &result {
                    DictationCleanup::Cleaned(text) =>
                        format!("accepted, {} chars", text.chars().count()),
                    other => format!("{other:?}"),
                }
            );
            if !matches!(result, DictationCleanup::Cleaned(_)) {
                long_not_cleaned.push(lang);
            }
            let log = std::fs::read_to_string(&log_path).unwrap();
            for line in log
                .lines()
                .filter(|l| l.contains("eval time"))
                .rev()
                .take(2)
            {
                println!("log: {}", line.trim());
            }
        }
        engine.stop_for_exit();
        assert_eq!(
            cleaned, expected_cleaned,
            "the guard's verdicts on the benchmark outputs"
        );
        assert!(
            long_not_cleaned.is_empty(),
            "long transcripts not cleaned: {long_not_cleaned:?}"
        );
    }
}

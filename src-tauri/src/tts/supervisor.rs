//! Parent side of the read-aloud worker: starts it, talks to it, and
//! replaces it when it dies.
//!
//! [`Supervisor`] holds at most one worker. A worker that dies or hangs
//! fails the request it was serving with [`TtsError::WorkerCrashed`]; the
//! next request starts a new one, never sooner than [`RESPAWN_INTERVAL`]
//! after the last start. After [`GPU_CRASH_LIMIT`] crashes on the GPU within
//! [`GPU_CRASH_WINDOW`], new workers run on the CPU, as the transcription
//! supervisor does after a GPU failure (`EngineSupervisor::retry_gpu`).

use super::protocol::{read_message, write_message, Files, Request, Response};
use super::{TtsError, WORKER_FLAG};
use crate::engine_supervisor::{wait_exit, LOG_LEVEL_ENV, LOG_LINE_PREFIX};
use log::{debug, error, info, warn, Level};
use std::collections::VecDeque;
use std::fmt;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::{Duration, Instant};
use tts_rs::engines::kokoro::LoadOptions;

/// GPU crashes within [`GPU_CRASH_WINDOW`] after which the worker is
/// respawned on the CPU.
pub const GPU_CRASH_LIMIT: usize = 2;
pub const GPU_CRASH_WINDOW: Duration = Duration::from_secs(10 * 60);
/// The least time between two worker starts.
pub const RESPAWN_INTERVAL: Duration = Duration::from_secs(2);
/// Loading reads and rewrites the 326 MB graph, compiles the GPU shaders
/// and warms up two voices: about 3 s here. A slow disk is slow, not hung.
const LOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a worker gets to exit after its stdin closes before it's killed.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
/// Worker stderr lines kept for crash reports.
const STDERR_TAIL_LINES: usize = 32;

/// Whether the next worker should run on the CPU, given the GPU crashes
/// within the last [`GPU_CRASH_WINDOW`].
pub fn should_disable_gpu(crashes_in_window: usize) -> bool {
    crashes_in_window >= GPU_CRASH_LIMIT
}

/// How long to wait before starting a worker, so starts are at least
/// [`RESPAWN_INTERVAL`] apart.
pub fn respawn_delay(last_spawn: Option<Instant>, now: Instant) -> Duration {
    last_spawn.map_or(Duration::ZERO, |last| {
        RESPAWN_INTERVAL.saturating_sub(now.saturating_duration_since(last))
    })
}

/// How long a synthesis may take before its worker counts as hung: far
/// more than the CPU fallback needs (about 20 ms per character).
fn synthesis_deadline(text: &str) -> Duration {
    Duration::from_secs(20) + Duration::from_millis(100) * text.chars().count() as u32
}

/// When the worker crashed on the GPU.
#[derive(Debug, Default)]
pub struct GpuCrashes(VecDeque<Instant>);

impl GpuCrashes {
    /// Records a crash at `at`; returns the crashes within the window that
    /// ends there, this one included.
    pub fn record(&mut self, at: Instant) -> usize {
        self.0
            .retain(|&crash| at.saturating_duration_since(crash) <= GPU_CRASH_WINDOW);
        self.0.push_back(at);
        self.0.len()
    }
}

/// Why a worker is gone.
#[derive(Debug)]
enum Failure {
    /// It exited (or its output closed): the status and its last words.
    Died(String),
    /// It did not answer in time and was killed.
    Hung(Duration),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Died(why) => write!(f, "the worker died ({why})"),
            Self::Hung(after) => write!(f, "the worker did not answer within {after:?}"),
        }
    }
}

/// What the loaded worker reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loaded {
    pub on_gpu: bool,
    pub graph_rewritten: bool,
}

/// Owns at most one worker; callers serialize on it (one request at a time).
pub struct Supervisor {
    files: Files,
    options: LoadOptions,
    worker: Option<Worker>,
    gpu_disabled: bool,
    gpu_crashes: GpuCrashes,
    last_spawn: Option<Instant>,
}

impl Supervisor {
    pub fn new(files: Files, options: LoadOptions) -> Self {
        Self {
            files,
            options,
            worker: None,
            gpu_disabled: false,
            gpu_crashes: GpuCrashes::default(),
            last_spawn: None,
        }
    }

    /// What the current worker loaded, if there is one.
    pub fn loaded(&self) -> Option<Loaded> {
        self.worker.as_ref().map(|w| w.loaded)
    }

    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.as_ref().map(|w| w.pid)
    }

    /// Starts and loads a worker unless one is running.
    pub fn ensure_worker(&mut self) -> Result<Loaded, TtsError> {
        if let Some(worker) = &self.worker {
            return Ok(worker.loaded);
        }
        let wait = respawn_delay(self.last_spawn, Instant::now());
        if !wait.is_zero() {
            debug!("Waiting {wait:?} before starting the read-aloud worker again");
            thread::sleep(wait);
        }
        self.last_spawn = Some(Instant::now());
        let prefer_gpu = self.options.prefer_gpu && !self.gpu_disabled;
        let mut worker = Worker::spawn()
            .map_err(|e| TtsError::Load(format!("could not start the speech worker: {e}")))?;
        let request = Request::Load {
            files: self.files.clone(),
            prefer_gpu,
            cpu_threads: self.options.cpu_threads,
        };
        match worker.call(&request, LOAD_TIMEOUT) {
            Ok((
                Response::Loaded {
                    on_gpu,
                    graph_rewritten,
                },
                _,
            )) => {
                worker.loaded = Loaded {
                    on_gpu,
                    graph_rewritten,
                };
                info!(
                    "Read-aloud worker (pid {}) ready on the {}",
                    worker.pid,
                    if on_gpu { "GPU" } else { "CPU" }
                );
                let loaded = worker.loaded;
                self.worker = Some(worker);
                Ok(loaded)
            }
            Ok((Response::Error(e), _)) => Err(TtsError::Load(e)),
            Ok((other, _)) => Err(TtsError::Load(format!("unexpected reply {other:?}"))),
            Err(failure) => {
                // Loading creates the WebGPU session, so a crash there is
                // the GPU's as much as one during synthesis.
                drop(worker);
                self.worker_lost(prefer_gpu, "loading");
                Err(TtsError::WorkerCrashed(format!("{failure} while loading")))
            }
        }
    }

    pub fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        speed: f32,
    ) -> Result<Vec<f32>, TtsError> {
        self.ensure_worker()?;
        let worker = self.worker.as_mut().expect("ensured");
        let request = Request::Synthesize {
            text: text.to_owned(),
            voice: voice.to_owned(),
            speed,
        };
        match worker.call(&request, synthesis_deadline(text)) {
            Ok((Response::Audio, samples)) => Ok(samples),
            Ok((Response::Error(e), _)) => Err(TtsError::Synthesis(e)),
            Ok((other, _)) => Err(TtsError::Synthesis(format!("unexpected reply {other:?}"))),
            Err(failure) => {
                let on_gpu = worker.loaded.on_gpu;
                self.worker = None;
                self.worker_lost(on_gpu, "synthesizing");
                Err(TtsError::WorkerCrashed(failure.to_string()))
            }
        }
    }

    /// Counts a lost worker against the GPU if it was using it.
    fn worker_lost(&mut self, on_gpu: bool, during: &str) {
        if !on_gpu {
            warn!("The read-aloud worker was lost while {during} on the CPU; the next request starts a new one");
            return;
        }
        let crashes = self.gpu_crashes.record(Instant::now());
        if should_disable_gpu(crashes) && !self.gpu_disabled {
            self.gpu_disabled = true;
            error!(
                "The read-aloud worker crashed {crashes} times on the GPU within {} minutes (last while {during}); reading aloud on the CPU from now on",
                GPU_CRASH_WINDOW.as_secs() / 60
            );
        } else {
            warn!("The read-aloud worker was lost while {during} on the GPU; the next request starts a new one");
        }
    }
}

/// Every worker process alive, for [`stop_all`].
static LIVE: Mutex<Vec<Weak<Mutex<Child>>>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Kills every read-aloud worker (app exit). The job
/// object would take them down with the app anyway; this does it first.
pub fn stop_all() {
    for child in lock(&LIVE).drain(..).filter_map(|c| c.upgrade()) {
        let mut child = lock(&child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// One worker process. Strict request/response. Dropping it closes the
/// worker's stdin, gives it [`SHUTDOWN_GRACE`] to exit, kills it otherwise,
/// and reaps it.
struct Worker {
    pid: u32,
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    replies: mpsc::Receiver<(Response, Vec<f32>)>,
    stderr_done: mpsc::Receiver<()>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    loaded: Loaded,
    /// Closing it kills the worker, also when the app crashes.
    #[cfg(windows)]
    _job: Option<crate::helper_process::Job>,
}

impl Worker {
    fn spawn() -> io::Result<Self> {
        let mut command = Command::new(worker_exe()?);
        command
            .arg(WORKER_FLAG)
            .env(LOG_LEVEL_ENV, log::max_level().as_str())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        crate::helper_process::hide_window(&mut command);
        let mut child = command.spawn()?;
        let pid = child.id();
        #[cfg(windows)]
        let job = match crate::helper_process::Job::kill_on_close(&child) {
            Ok(job) => Some(job),
            Err(e) => {
                warn!("The read-aloud worker is not in a kill-on-close job: {e}");
                None
            }
        };
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let child = Arc::new(Mutex::new(child));
        lock(&LIVE).retain(|c| c.strong_count() > 0);
        lock(&LIVE).push(Arc::downgrade(&child));

        let (reply_tx, replies) = mpsc::channel();
        let (stderr_done_tx, stderr_done) = mpsc::channel();
        let stderr_tail = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_TAIL_LINES)));
        // Built before the threads so a failure below still reaps the child.
        let worker = Worker {
            pid,
            child,
            stdin,
            replies,
            stderr_done,
            stderr_tail: Arc::clone(&stderr_tail),
            loaded: Loaded {
                on_gpu: false,
                graph_rewritten: false,
            },
            #[cfg(windows)]
            _job: job,
        };
        thread::Builder::new()
            .name("tts-worker-out".into())
            .spawn(move || {
                let mut stdout = BufReader::new(stdout);
                loop {
                    match read_message::<Response>(&mut stdout) {
                        Ok(Some(reply)) => {
                            if reply_tx.send(reply).is_err() {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            error!("Read-aloud worker protocol error: {e}");
                            break;
                        }
                    }
                }
            })?;
        // Always drain stderr: a full pipe would block the worker.
        thread::Builder::new()
            .name("tts-worker-err".into())
            .spawn(move || {
                for line in BufReader::new(stderr).split(b'\n') {
                    let Ok(line) = line else { break };
                    let line = String::from_utf8_lossy(&line);
                    let line = line.strip_suffix('\r').unwrap_or(&line).to_string();
                    forward_worker_log(&line);
                    let mut tail = lock(&stderr_tail);
                    if tail.len() == STDERR_TAIL_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(line);
                }
                let _ = stderr_done_tx.send(());
            })?;
        debug!("Started the read-aloud worker (pid {pid})");
        Ok(worker)
    }

    /// Sends one request and waits up to `deadline` for its reply. Hitting
    /// the deadline kills the worker; after any failure the handle is dead.
    fn call(
        &mut self,
        request: &Request,
        deadline: Duration,
    ) -> Result<(Response, Vec<f32>), Failure> {
        let sent = match self.stdin.as_mut() {
            Some(stdin) => write_message(stdin, request, None).is_ok(),
            None => false,
        };
        if !sent {
            return Err(self.died());
        }
        match self.replies.recv_timeout(deadline) {
            Ok(reply) => Ok(reply),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = lock(&self.child).kill();
                error!(
                    "Read-aloud worker (pid {}) did not answer within {deadline:?}; killed it. Its last output:\n{}",
                    self.pid,
                    self.tail().join("\n")
                );
                Err(Failure::Hung(deadline))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(self.died()),
        }
    }

    /// The worker's output closed: collect its exit status and last words.
    fn died(&mut self) -> Failure {
        let _ = self.stderr_done.recv_timeout(Duration::from_secs(1));
        let status = {
            let mut child = lock(&self.child);
            match wait_exit(&mut child, Duration::from_secs(1)) {
                Some(status) => status.to_string(),
                None => {
                    let _ = child.kill();
                    "unresponsive after closing its output; killed".to_string()
                }
            }
        };
        let tail = self.tail();
        error!(
            "Read-aloud worker (pid {}) died: {status}. Its last output:\n{}",
            self.pid,
            tail.join("\n")
        );
        Failure::Died(status)
    }

    fn tail(&self) -> Vec<String> {
        lock(&self.stderr_tail).iter().cloned().collect()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Closing stdin tells the worker to exit (it ends on EOF).
        self.stdin = None;
        let mut child = lock(&self.child);
        if wait_exit(&mut child, SHUTDOWN_GRACE).is_none() {
            warn!(
                "Read-aloud worker (pid {}) did not exit within {SHUTDOWN_GRACE:?}; killing it",
                self.pid
            );
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The program a worker runs: this very executable (the app, or a bench
/// that dispatches on [`WORKER_FLAG`] the same way). Under `cargo test` it
/// is the test harness, so tests use the built app instead.
fn worker_exe() -> io::Result<PathBuf> {
    #[cfg(test)]
    return Ok(std::env::var_os("LOCAL_VOICE_TTS_WORKER_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(if cfg!(windows) {
                "target/debug/handy.exe"
            } else {
                "target/debug/handy"
            })
        }));
    #[cfg(not(test))]
    crate::engine_supervisor::worker_exe()
}

/// Re-logs a worker stderr line here. Structured lines keep their level;
/// anything else is raw native output (ONNX Runtime, Dawn).
fn forward_worker_log(line: &str) {
    const TARGET: &str = "tts_worker";
    if let Some(rest) = line.strip_prefix(LOG_LINE_PREFIX) {
        let mut parts = rest.splitn(3, '\t');
        if let (Some(level), Some(target), Some(message)) =
            (parts.next(), parts.next(), parts.next())
        {
            let level = level.parse::<Level>().unwrap_or(Level::Info);
            log::log!(target: TARGET, level, "[{target}] {message}");
            return;
        }
    }
    log::info!(target: TARGET, "{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_gpu_crash_disables_the_gpu() {
        assert!(!should_disable_gpu(0));
        assert!(!should_disable_gpu(1));
        assert!(should_disable_gpu(2));
        assert!(should_disable_gpu(3));
    }

    #[test]
    fn crashes_count_within_ten_minutes_only() {
        let t0 = Instant::now();
        let mut crashes = GpuCrashes::default();
        assert_eq!(crashes.record(t0), 1);
        assert_eq!(crashes.record(t0 + Duration::from_secs(9 * 60)), 2);

        let mut crashes = GpuCrashes::default();
        assert_eq!(crashes.record(t0), 1);
        assert_eq!(
            crashes.record(t0 + GPU_CRASH_WINDOW + Duration::from_secs(1)),
            1
        );
        assert_eq!(
            crashes.record(t0 + GPU_CRASH_WINDOW + Duration::from_secs(2)),
            2
        );
    }

    #[test]
    fn workers_start_at_least_two_seconds_apart() {
        let t0 = Instant::now();
        assert_eq!(respawn_delay(None, t0), Duration::ZERO);
        assert_eq!(respawn_delay(Some(t0), t0), Duration::from_secs(2));
        assert_eq!(
            respawn_delay(Some(t0), t0 + Duration::from_millis(500)),
            Duration::from_millis(1500)
        );
        assert_eq!(
            respawn_delay(Some(t0), t0 + Duration::from_secs(3)),
            Duration::ZERO
        );
    }

    #[test]
    fn a_long_text_gets_a_longer_deadline() {
        assert_eq!(synthesis_deadline(""), Duration::from_secs(20));
        assert_eq!(
            synthesis_deadline(&"a".repeat(100)),
            Duration::from_secs(30)
        );
    }
}

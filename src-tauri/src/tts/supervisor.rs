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
use std::sync::atomic::{AtomicBool, Ordering};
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
/// How long a cancelled synthesis may run on before its worker is killed.
/// A chunk on the GPU takes at most about 1.6 s (40 words), so a stop
/// almost never kills the worker; killing it would make the next read pay
/// about 2.7 s to load a new one.
pub const CANCEL_GRACE: Duration = Duration::from_secs(2);
/// How often a call waiting for its reply checks for a cancel.
const CANCEL_POLL: Duration = Duration::from_millis(50);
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

/// How long a synthesis may take before its worker counts as hung: more
/// than twice what the CPU fallback needs (about 20 ms per character).
fn synthesis_deadline(text: &str) -> Duration {
    Duration::from_secs(5) + Duration::from_millis(50) * text.chars().count() as u32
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
    /// Its call was cancelled and it did not finish within the grace
    /// period, so it was killed. Not the GPU's fault.
    Cancelled,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Died(why) => write!(f, "the worker died ({why})"),
            Self::Hung(after) => write!(f, "the worker did not answer within {after:?}"),
            Self::Cancelled => write!(f, "the call was cancelled"),
        }
    }
}

/// What the loaded worker reported.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Loaded {
    pub on_gpu: bool,
    pub graph_rewritten: bool,
    /// Why it runs on the CPU although the GPU was wanted.
    pub cpu_reason: Option<String>,
}

/// Builds the command that starts a worker.
type Launch = Box<dyn Fn() -> io::Result<Command> + Send>;

/// Owns at most one worker; callers serialize on it (one request at a time).
pub struct Supervisor {
    files: Files,
    options: LoadOptions,
    worker: Option<Worker>,
    gpu_disabled: bool,
    gpu_crashes: GpuCrashes,
    last_spawn: Option<Instant>,
    cancel_grace: Duration,
    launch: Launch,
    /// Set once the app exits ([`EXITING`]; tests use their own).
    exiting: &'static AtomicBool,
    /// The next worker loads at below-normal priority, then runs at normal
    /// priority ([`Self::load_in_background`]).
    background_load: bool,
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
            cancel_grace: CANCEL_GRACE,
            launch: Box::new(worker_command),
            exiting: &EXITING,
            background_load: false,
        }
    }

    /// Loads the next worker at below-normal priority (a preload nobody is
    /// waiting for); it runs at normal priority once loaded.
    pub fn load_in_background(&mut self) {
        self.background_load = true;
    }

    /// What the current worker loaded, if there is one.
    pub fn loaded(&self) -> Option<Loaded> {
        self.worker.as_ref().map(|w| w.loaded.clone())
    }

    /// Whether new workers run on the CPU after [`GPU_CRASH_LIMIT`] GPU
    /// crashes.
    pub fn gpu_disabled(&self) -> bool {
        self.gpu_disabled
    }

    #[cfg(test)]
    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.as_ref().map(|w| w.pid)
    }

    /// Whether the current worker has exited (and is not yet replaced).
    #[cfg(test)]
    pub fn worker_exited(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.exited().is_some())
    }

    /// Starts and loads a worker unless one is running. Refuses once the
    /// app is exiting.
    pub fn ensure_worker(&mut self) -> Result<Loaded, TtsError> {
        if self.exiting() {
            return Err(TtsError::ShuttingDown);
        }
        if let Some(worker) = &self.worker {
            return Ok(worker.loaded.clone());
        }
        let wait = respawn_delay(self.last_spawn, Instant::now());
        if !wait.is_zero() {
            debug!("Waiting {wait:?} before starting the read-aloud worker again");
            thread::sleep(wait);
        }
        self.last_spawn = Some(Instant::now());
        let prefer_gpu = self.options.prefer_gpu && !self.gpu_disabled;
        let mut worker = (self.launch)()
            .and_then(Worker::spawn_command)
            .map_err(|e| TtsError::Load(format!("could not start the speech worker: {e}")))?;
        let background = std::mem::take(&mut self.background_load);
        if background {
            worker.set_background(true);
        }
        let request = Request::Load {
            files: self.files.clone(),
            prefer_gpu,
            cpu_threads: self.options.cpu_threads,
        };
        match worker.call(&request, LOAD_TIMEOUT, &|| false, Duration::ZERO) {
            Ok((
                Response::Loaded {
                    on_gpu,
                    graph_rewritten,
                    cpu_reason,
                },
                _,
            )) => {
                worker.loaded = Loaded {
                    on_gpu,
                    graph_rewritten,
                    cpu_reason,
                };
                if background {
                    worker.set_background(false);
                }
                info!(
                    "Read-aloud worker (pid {}) ready on the {}",
                    worker.pid,
                    if on_gpu { "GPU" } else { "CPU" }
                );
                let loaded = worker.loaded.clone();
                self.worker = Some(worker);
                Ok(loaded)
            }
            Ok((Response::Error(e), _)) => Err(TtsError::Load(e)),
            Ok((other, _)) => Err(TtsError::Load(format!("unexpected reply {other:?}"))),
            Err(failure) => {
                // Loading creates the WebGPU session, so a crash there is
                // the GPU's as much as one during synthesis.
                drop(worker);
                if self.exiting() {
                    return Err(TtsError::ShuttingDown);
                }
                self.worker_lost(prefer_gpu, "loading");
                Err(TtsError::WorkerCrashed(format!("{failure} while loading")))
            }
        }
    }

    /// Synthesizes `text`. `cancelled` is polled while the worker works:
    /// once it returns `true` the call ends with [`TtsError::Cancelled`],
    /// when the worker answers (its audio is dropped) or, if that takes
    /// longer than [`CANCEL_GRACE`], by killing the worker.
    pub fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        speed: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError> {
        self.reap_idle_death();
        self.ensure_worker()?;
        if cancelled() {
            return Err(TtsError::Cancelled);
        }
        let grace = self.cancel_grace;
        let worker = self.worker.as_mut().expect("ensured");
        let request = Request::Synthesize {
            text: text.to_owned(),
            voice: voice.to_owned(),
            speed,
        };
        match worker.call(&request, synthesis_deadline(text), cancelled, grace) {
            // Finished within the grace: drop the audio, keep the worker.
            Ok(_) if cancelled() => Err(TtsError::Cancelled),
            Ok((Response::Audio, samples)) => Ok(samples),
            Ok((Response::Error(e), _)) => Err(TtsError::Synthesis(e)),
            Ok((other, _)) => Err(TtsError::Synthesis(format!("unexpected reply {other:?}"))),
            Err(failure) => {
                let on_gpu = worker.loaded.on_gpu;
                self.worker = None;
                Err(self.lose_worker(failure, on_gpu, "synthesizing"))
            }
        }
    }

    /// Drops a worker that exited since its last call (a driver reset, say),
    /// so the call starts a new one instead of failing. It counts as a
    /// crash like any other.
    fn reap_idle_death(&mut self) {
        if self.exiting() {
            return;
        }
        let Some(worker) = &self.worker else { return };
        let Some(status) = worker.exited() else {
            return;
        };
        error!(
            "Read-aloud worker (pid {}) died while idle: {status}. Its last output:\n{}",
            worker.pid,
            worker.tail().join("\n")
        );
        let on_gpu = worker.loaded.on_gpu;
        self.worker = None;
        self.worker_lost(on_gpu, "idle");
    }

    /// Accounts for a worker that is gone and gives the call's error. A
    /// worker killed for a cancel or by the app's exit is no crash.
    fn lose_worker(&mut self, failure: Failure, on_gpu: bool, during: &str) -> TtsError {
        if let Failure::Cancelled = failure {
            return TtsError::Cancelled;
        }
        if self.exiting() {
            return TtsError::ShuttingDown;
        }
        self.worker_lost(on_gpu, during);
        TtsError::WorkerCrashed(failure.to_string())
    }

    fn exiting(&self) -> bool {
        self.exiting.load(Ordering::SeqCst)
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

/// Set by [`stop_all`]: from then on no worker starts.
static EXITING: AtomicBool = AtomicBool::new(false);

/// Lets workers start again after [`stop_all`], for tests that go on.
#[cfg(test)]
pub fn allow_after_exit() {
    EXITING.store(false, Ordering::SeqCst);
}

/// Every worker process alive, for [`stop_all`].
static LIVE: Mutex<Vec<Weak<Mutex<Child>>>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Kills every read-aloud worker (app exit), and keeps new ones from
/// starting: a later request fails with [`TtsError::ShuttingDown`] and
/// counts no crash. The job object would take them down with the app
/// anyway; this does it first.
pub fn stop_all() {
    EXITING.store(true, Ordering::SeqCst);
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
    /// Runs the worker at below-normal priority (a background load) or at
    /// normal priority again.
    fn set_background(&self, on: bool) {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::Foundation::HANDLE;
            use windows::Win32::System::Threading::{
                SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
            };
            let class = if on {
                BELOW_NORMAL_PRIORITY_CLASS
            } else {
                NORMAL_PRIORITY_CLASS
            };
            let child = lock(&self.child);
            // SAFETY: the child's handle is open while `child` is borrowed.
            if let Err(e) = unsafe { SetPriorityClass(HANDLE(child.as_raw_handle()), class) } {
                warn!("Could not set the read-aloud worker's priority: {e}");
            }
        }
        #[cfg(not(windows))]
        let _ = on;
    }

    /// Starts `command` as a worker ([`worker_command`], or a stand-in in
    /// tests).
    fn spawn_command(mut command: Command) -> io::Result<Self> {
        command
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
            loaded: Loaded::default(),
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

    /// Sends one request and waits up to `deadline` for its reply, or for
    /// `grace` once `cancelled` returns `true` (checked every
    /// [`CANCEL_POLL`]). Running out of either kills the worker; after any
    /// failure the handle is dead. A reply is returned even if the call was
    /// cancelled meanwhile.
    fn call(
        &mut self,
        request: &Request,
        deadline: Duration,
        cancelled: &dyn Fn() -> bool,
        grace: Duration,
    ) -> Result<(Response, Vec<f32>), Failure> {
        let sent = match self.stdin.as_mut() {
            Some(stdin) => write_message(stdin, request, None).is_ok(),
            None => false,
        };
        if !sent {
            return Err(self.died());
        }
        let hung_at = Instant::now() + deadline;
        let mut cancel_kill_at: Option<Instant> = None;
        loop {
            let now = Instant::now();
            if cancel_kill_at.is_none() && cancelled() {
                cancel_kill_at = Some(now + grace);
            }
            let kill_at = cancel_kill_at.map_or(hung_at, |at| at.min(hung_at));
            if now >= kill_at {
                let _ = lock(&self.child).kill();
                if cancel_kill_at.is_some_and(|at| at < hung_at) {
                    info!(
                        "Read-aloud worker (pid {}) was still busy {grace:?} after a cancel; killed it",
                        self.pid
                    );
                    return Err(Failure::Cancelled);
                }
                error!(
                    "Read-aloud worker (pid {}) did not answer within {deadline:?}; killed it. Its last output:\n{}",
                    self.pid,
                    self.tail().join("\n")
                );
                return Err(Failure::Hung(deadline));
            }
            let wait = if cancel_kill_at.is_some() {
                kill_at - now
            } else {
                (kill_at - now).min(CANCEL_POLL)
            };
            match self.replies.recv_timeout(wait) {
                Ok(reply) => return Ok(reply),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(self.died()),
            }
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

    /// How the worker exited, if it has.
    fn exited(&self) -> Option<String> {
        match lock(&self.child).try_wait() {
            Ok(status) => status.map(|s| s.to_string()),
            Err(e) => {
                warn!(
                    "Could not check the read-aloud worker (pid {}): {e}",
                    self.pid
                );
                None
            }
        }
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

/// The command that starts a real worker.
fn worker_command() -> io::Result<Command> {
    let mut command = Command::new(worker_exe()?);
    command
        .arg(WORKER_FLAG)
        .env(LOG_LEVEL_ENV, log::max_level().as_str());
    Ok(command)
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
        assert_eq!(synthesis_deadline(""), Duration::from_secs(5));
        assert_eq!(
            synthesis_deadline(&"a".repeat(100)),
            Duration::from_secs(10)
        );
    }

    fn supervisor() -> Supervisor {
        let none = PathBuf::new();
        let files = Files {
            runtime: none.clone(),
            model: none.clone(),
            voices: none.clone(),
            espeak: none.clone(),
            espeak_data_root: none,
        };
        Supervisor::new(files, LoadOptions::default())
    }

    /// A stand-in worker: `cmd /C <script>`, "loaded" on the GPU or not.
    #[cfg(windows)]
    fn stand_in(script: &str, on_gpu: bool) -> Worker {
        let mut command = Command::new("cmd");
        command.args(["/C", script]);
        let mut worker = Worker::spawn_command(command).expect("start cmd");
        worker.loaded.on_gpu = on_gpu;
        worker
    }

    /// Reads the request and never answers, like a worker stuck on the GPU.
    #[cfg(windows)]
    const SILENT: &str = "ping -n 30 127.0.0.1 >NUL";

    #[cfg(windows)]
    #[test]
    fn a_background_worker_runs_below_normal_priority() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::{
            GetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        };
        let worker = stand_in(SILENT, false);
        let class = || {
            let child = lock(&worker.child);
            // SAFETY: the child's handle is open while `child` is borrowed.
            unsafe { GetPriorityClass(HANDLE(child.as_raw_handle())) }
        };
        worker.set_background(true);
        assert_eq!(class(), BELOW_NORMAL_PRIORITY_CLASS.0);
        worker.set_background(false);
        assert_eq!(class(), NORMAL_PRIORITY_CLASS.0);
    }

    #[test]
    fn a_cancel_never_counts_against_the_gpu() {
        let mut supervisor = supervisor();
        for _ in 0..GPU_CRASH_LIMIT {
            let error = supervisor.lose_worker(Failure::Cancelled, true, "synthesizing");
            assert!(matches!(error, TtsError::Cancelled), "{error:?}");
        }
        assert!(
            !supervisor.gpu_disabled,
            "two cancels moved read aloud to the CPU"
        );

        for _ in 0..GPU_CRASH_LIMIT {
            let error = supervisor.lose_worker(Failure::Died("1".into()), true, "synthesizing");
            assert!(matches!(error, TtsError::WorkerCrashed(_)), "{error:?}");
        }
        assert!(supervisor.gpu_disabled(), "two real crashes keep the GPU");
    }

    #[test]
    #[cfg(windows)]
    fn a_cancelled_call_kills_a_silent_worker_after_the_grace() {
        let mut worker = stand_in(SILENT, true);
        let request = Request::Synthesize {
            text: "Hello.".into(),
            voice: "af_heart".into(),
            speed: 1.0,
        };
        let started = Instant::now();
        let cancel_at = Duration::from_millis(100);
        let grace = Duration::from_millis(300);
        let result = worker.call(
            &request,
            Duration::from_secs(5),
            &|| started.elapsed() >= cancel_at,
            grace,
        );
        let took = started.elapsed();
        assert!(matches!(result, Err(Failure::Cancelled)), "{result:?}");
        assert!(
            took >= cancel_at + grace && took < cancel_at + grace + Duration::from_millis(300),
            "took {took:?}"
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.exited().is_none() {
            assert!(
                Instant::now() < deadline,
                "the cancelled worker was not killed"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_silent_worker_is_hung_at_the_deadline() {
        let mut worker = stand_in(SILENT, true);
        let request = Request::Synthesize {
            text: "Hello.".into(),
            voice: "af_heart".into(),
            speed: 1.0,
        };
        let started = Instant::now();
        let result = worker.call(
            &request,
            Duration::from_millis(300),
            &|| false,
            Duration::from_millis(100),
        );
        assert!(matches!(result, Err(Failure::Hung(_))), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    #[cfg(windows)]
    fn cancelled_synthesis_keeps_the_gpu() {
        let mut supervisor = supervisor();
        supervisor.cancel_grace = Duration::from_millis(200);
        for _ in 0..GPU_CRASH_LIMIT {
            supervisor.worker = Some(stand_in(SILENT, true));
            let started = Instant::now();
            let result = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| {
                started.elapsed() >= Duration::from_millis(100)
            });
            assert!(matches!(result, Err(TtsError::Cancelled)), "{result:?}");
            assert!(
                started.elapsed() < Duration::from_secs(1),
                "{:?}",
                started.elapsed()
            );
            assert!(supervisor.worker.is_none(), "kept a killed worker");
        }
        assert!(!supervisor.gpu_disabled);
        assert!(
            supervisor.gpu_crashes.0.is_empty(),
            "{:?}",
            supervisor.gpu_crashes
        );
    }

    #[test]
    #[cfg(windows)]
    fn a_cancel_before_the_request_sends_nothing() {
        let mut supervisor = supervisor();
        supervisor.worker = Some(stand_in(SILENT, true));
        let started = Instant::now();
        let result = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| true);
        assert!(matches!(result, Err(TtsError::Cancelled)), "{result:?}");
        assert!(started.elapsed() < Duration::from_millis(100));
        assert!(supervisor.worker.is_some(), "an unused worker was dropped");
    }

    #[test]
    #[cfg(windows)]
    fn a_worker_that_died_while_idle_counts_as_a_gpu_crash() {
        let mut supervisor = supervisor();
        let worker = stand_in("exit 3", true);
        let deadline = Instant::now() + Duration::from_secs(5);
        while worker.exited().is_none() {
            assert!(Instant::now() < deadline, "cmd /C exit 3 did not exit");
            thread::sleep(Duration::from_millis(20));
        }
        supervisor.worker = Some(worker);
        supervisor.reap_idle_death();
        assert!(supervisor.worker.is_none(), "kept a dead worker");
        assert_eq!(supervisor.gpu_crashes.0.len(), 1);
    }

    /// Counts the workers the supervisor tries to start; none starts.
    fn count_launches(supervisor: &mut Supervisor) -> Arc<std::sync::atomic::AtomicUsize> {
        let launches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&launches);
        supervisor.launch = Box::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::other("no real worker in unit tests"))
        });
        launches
    }

    #[test]
    #[cfg(windows)]
    fn a_worker_that_dies_mid_request_is_a_crash_and_replaced() {
        let mut supervisor = supervisor();
        let launches = count_launches(&mut supervisor);
        // Reads the request, then dies about a second later.
        supervisor.worker = Some(stand_in("ping -n 2 127.0.0.1 >NUL & exit 3", true));
        let result = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| false);
        assert!(
            matches!(result, Err(TtsError::WorkerCrashed(_))),
            "{result:?}"
        );
        assert!(supervisor.worker.is_none());
        assert_eq!(supervisor.gpu_crashes.0.len(), 1);
        assert_eq!(launches.load(Ordering::SeqCst), 0);

        let next = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| false);
        assert!(matches!(next, Err(TtsError::Load(_))), "{next:?}");
        assert_eq!(
            launches.load(Ordering::SeqCst),
            1,
            "the next call did not respawn"
        );
    }

    #[test]
    #[cfg(windows)]
    fn after_exit_a_dead_worker_is_neither_a_crash_nor_replaced() {
        let mut supervisor = supervisor();
        let launches = count_launches(&mut supervisor);
        supervisor.exiting = Box::leak(Box::new(AtomicBool::new(true)));
        let worker = stand_in("exit 3", true);
        let deadline = Instant::now() + Duration::from_secs(5);
        while worker.exited().is_none() {
            assert!(Instant::now() < deadline, "cmd /C exit 3 did not exit");
            thread::sleep(Duration::from_millis(20));
        }
        supervisor.worker = Some(worker);

        let result = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| false);
        assert!(matches!(result, Err(TtsError::ShuttingDown)), "{result:?}");
        assert!(supervisor.gpu_crashes.0.is_empty(), "counted as a crash");
        assert_eq!(
            launches.load(Ordering::SeqCst),
            0,
            "started a worker after exit"
        );
    }

    #[test]
    #[cfg(windows)]
    fn after_exit_a_call_in_flight_is_no_crash() {
        let mut supervisor = supervisor();
        let exiting: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
        supervisor.exiting = exiting;
        // Dies about a second after the request, as stop_all would end it.
        supervisor.worker = Some(stand_in("ping -n 2 127.0.0.1 >NUL & exit 3", true));
        thread::spawn(|| {
            thread::sleep(Duration::from_millis(200));
            exiting.store(true, Ordering::SeqCst);
        });
        let result = supervisor.synthesize("Hello.", "af_heart", 1.0, &|| false);
        assert!(matches!(result, Err(TtsError::ShuttingDown)), "{result:?}");
        assert!(supervisor.gpu_crashes.0.is_empty(), "counted as a crash");
    }

    #[test]
    #[cfg(windows)]
    fn a_live_idle_worker_is_kept() {
        let mut supervisor = supervisor();
        supervisor.worker = Some(stand_in(SILENT, true));
        supervisor.reap_idle_death();
        assert!(supervisor.worker.is_some());
        assert!(supervisor.gpu_crashes.0.is_empty());
    }
}

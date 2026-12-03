//! The `llama-server` process: arguments, GPU choice, start, health, warm-up
//! and teardown. Nothing here needs the app, so the on-device test drives it
//! directly; [`super::CleanupEngine`] adds assets, settings and notices.

use std::fs::File;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// How long the model may take to load before we give up on this start.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(20);
const HEALTH_POLL: Duration = Duration::from_millis(200);
/// Generous: the first run of a freshly unpacked `llama-server.exe` took
/// about 23 s on the development laptop (the 41 MB Vulkan DLL being scanned
/// on first load); later runs take 0.2 s. Listing devices first absorbs that
/// wait, so the server's own start fits [`HEALTH_TIMEOUT`].
const LIST_DEVICES_TIMEOUT: Duration = Duration::from_secs(60);
const WARM_UP_TIMEOUT: Duration = Duration::from_secs(30);

/// The flags the cleanup benchmark measured (docs/benchmarks/cleanup.md):
/// all layers on the GPU, a 2048-token context, one slot, the model's own
/// chat template with thinking off, no web UI, loopback only. `--device` pins
/// the GPU transcription uses; without it llama.cpp may spread the model over
/// every GPU, the integrated one included.
///
/// `--temp 0` makes the benchmark's per-request temperature the server's
/// default, so a plain `llm_client` request, which sends none, gets the
/// measured output. `--n-predict 800` caps a reply at twice the benchmark's
/// `max_tokens` 400: a cleaned 1,400-character Spanish transcript took 348
/// tokens (punctuation makes a reply longer than its transcript), so 400
/// would cut replies near `dictation::MAX_CLEANUP_CHARS`, and a cut reply
/// can still pass the guard. 800 leaves room in the 2048-token context for
/// the system prompt (about 520 tokens) and the transcript (at most about
/// 400). The fixtures' replies are under 100 tokens either way.
///
/// Loopback is reachable by any local process and by web pages (llama-server
/// allows every CORS origin), so each start gets a random API key (passed in
/// the environment by [`server_command`], not here) and the `/slots`
/// endpoint, which would show the last transcript, is off.
pub fn server_args(model: &Path, port: u16, vulkan_device: Option<u32>) -> Vec<String> {
    let mut args: Vec<String> = [
        "-m",
        &model.to_string_lossy(),
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "-ngl",
        "99",
        "-c",
        "2048",
        "-np",
        "1",
        "--no-webui",
        "--jinja",
        "--reasoning",
        "off",
        "--no-slots",
        "--temp",
        "0",
        "--n-predict",
        "800",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(n) = vulkan_device {
        args.push("--device".to_string());
        args.push(format!("Vulkan{n}"));
    }
    args
}

/// A fresh API key for one start: 16 random bytes as 32 lowercase hex chars.
pub fn new_api_key() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("no randomness for the API key: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The server's command: `args`, with the API key in `LLAMA_API_KEY` (b12927
/// reads it like `--api-key`). Any local process can read another's command
/// line, but not its environment.
fn server_command(exe: &Path, args: &[String], api_key: &str) -> Command {
    let mut command = Command::new(exe);
    command
        .args(args)
        .env("LLAMA_API_KEY", api_key)
        .current_dir(exe.parent().unwrap_or(Path::new(".")));
    command
}

/// `(N, name)` for each `VulkanN` in the output of `llama-server
/// --list-devices`, whose lines look like
/// `  Vulkan1: NVIDIA GeForce RTX 5070 Laptop GPU (7891 MiB, 7123 MiB free)`.
fn vulkan_devices(list_devices_output: &str) -> impl Iterator<Item = (u32, &str)> {
    list_devices_output.lines().filter_map(|line| {
        let (id, rest) = line.trim().split_once(':')?;
        let index = id.strip_prefix("Vulkan")?.parse().ok()?;
        let name = match rest.rfind(" (") {
            Some(memory) => &rest[..memory],
            None => rest,
        };
        Some((index, name.trim()))
    })
}

/// The `VulkanN` index whose name is `gpu_name`. llama.cpp numbers Vulkan
/// devices itself, so the GPU is matched by name, not by transcribe-cpp's
/// index.
pub fn vulkan_device_index(list_devices_output: &str, gpu_name: &str) -> Option<u32> {
    let wanted = gpu_name.trim();
    if wanted.is_empty() {
        return None;
    }
    vulkan_devices(list_devices_output)
        .find_map(|(index, name)| name.eq_ignore_ascii_case(wanted).then_some(index))
}

/// The device for `--device`: the GPU transcription uses when llama.cpp lists
/// it by that name, else the first NVIDIA GPU (also when transcription runs
/// on the CPU, since cleanup only runs on a GPU), else none. Without
/// `--device`, llama.cpp may put the model on the integrated GPU.
pub fn choose_vulkan_device(list_devices_output: &str, gpu_name: Option<&str>) -> Option<u32> {
    gpu_name
        .and_then(|name| vulkan_device_index(list_devices_output, name))
        .or_else(|| {
            vulkan_devices(list_devices_output).find_map(|(index, name)| {
                name.to_ascii_lowercase()
                    .contains("nvidia")
                    .then_some(index)
            })
        })
}

/// Which downloaded asset a failed start points at, so the engine can drop
/// its marker and the next `ensure` fetches it again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadAsset {
    Server,
    Model,
}

/// Why a start failed, and which asset (if any) is to blame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartFailure {
    pub message: String,
    pub bad_asset: Option<BadAsset>,
}

impl StartFailure {
    fn new(message: impl Into<String>, bad_asset: Option<BadAsset>) -> Self {
        Self {
            message: message.into(),
            bad_asset,
        }
    }
}

/// Windows loader failures: a DLL next to `llama-server.exe` is missing
/// (`STATUS_DLL_NOT_FOUND`) or not a valid image (`STATUS_INVALID_IMAGE_FORMAT`).
const BROKEN_BINARY_EXIT_CODES: [u32; 2] = [0xC000_0135, 0xC000_007B];

/// Blames the asset behind a server that exited before it was healthy.
/// llama.cpp logs "error loading model" both for a bad GGUF and for a GPU out
/// of memory; only the first is the file's fault, and re-downloading 2.5 GB
/// would not fix the second.
pub fn blame(exit_code: Option<i32>, log: &str) -> Option<BadAsset> {
    if exit_code.is_some_and(|code| BROKEN_BINARY_EXIT_CODES.contains(&(code as u32))) {
        return Some(BadAsset::Server);
    }
    let log = log.to_ascii_lowercase();
    let load_failed = log.contains("error loading model") || log.contains("failed to load model");
    let out_of_memory = [
        "failed to allocate",
        "allocation of size",
        "unable to allocate",
        "out of memory",
        "outofdevicememory",
    ]
    .iter()
    .any(|m| log.contains(m));
    (load_failed && !out_of_memory).then_some(BadAsset::Model)
}

/// A running, healthy `llama-server`. Dropping it kills the process.
pub struct Running {
    child: Child,
    port: u16,
    api_key: String,
    /// Closing the job kills the process even if this one dies first.
    #[cfg(windows)]
    _job: Option<job::Job>,
}

impl Running {
    /// The OpenAI-compatible base URL (`.../v1`) for `llm_client`.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    /// The bearer token every request needs (`/health` is open).
    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// `Some` once the process has exited.
    pub fn exited(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.exited().is_none() {
            log::info!("stopping llama-server (pid {})", self.child.id());
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// The server executable in an unpacked `server_dir`.
pub fn exe_path(server_dir: &Path) -> PathBuf {
    server_dir.join(exe_name())
}

/// The name llama.cpp lists for `VulkanN`, for the log.
pub fn device_name(list_devices_output: &str, n: u32) -> &str {
    vulkan_devices(list_devices_output)
        .find(|d| d.0 == n)
        .map_or("?", |d| d.1)
}

/// Starts `llama-server.exe` from `server_dir` on `model` and the Vulkan
/// device `device` (from [`choose_vulkan_device`]; cleanup never runs on the
/// CPU), waits for `/health` and sends one warm-up request. `log_path`
/// receives the server's output (overwritten on each start).
pub async fn start(
    server_dir: &Path,
    model: &Path,
    device: u32,
    log_path: &Path,
) -> Result<Running, StartFailure> {
    let exe = exe_path(server_dir);
    if !exe.is_file() {
        return Err(StartFailure::new(
            format!("{} is missing", exe.display()),
            Some(BadAsset::Server),
        ));
    }

    let port = free_port().map_err(|e| StartFailure::new(format!("no free port: {e}"), None))?;
    let api_key = new_api_key().map_err(|e| StartFailure::new(e, None))?;
    let args = server_args(model, port, Some(device));
    let mut running = spawn(&exe, &args, port, api_key, log_path)?;
    log::info!(
        "started llama-server (pid {}) on port {port}: {}",
        running.pid(),
        args.join(" ")
    );

    let client = http_client(HEALTH_POLL * 5)
        .map_err(|e| StartFailure::new(format!("http client: {e}"), None))?;
    wait_healthy(&mut running, &client, log_path).await?;
    warm_up(&running).await;
    Ok(running)
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// An OS-assigned free port on loopback. It is released before the server
/// binds it, which leaves a tiny window for another process to take it; the
/// server would then exit and the next `ensure_running` picks a new one.
fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// Local traffic only: never through a system proxy.
fn http_client(timeout: Duration) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
}

fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// `llama-server --list-devices` output (stdout and stderr), or "" if it
/// can't run or doesn't finish in [`LIST_DEVICES_TIMEOUT`]. The first run of
/// a freshly unpacked server is the slow one, so listing before
/// [`start`] keeps that delay out of the health wait.
pub async fn list_devices(exe: &Path) -> String {
    let exe = exe.to_path_buf();
    let run = tokio::task::spawn_blocking(move || -> std::io::Result<Option<String>> {
        let mut command = Command::new(&exe);
        command
            .arg("--list-devices")
            .current_dir(exe.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_window(&mut command);
        let mut child = command.spawn()?;
        let started = Instant::now();
        // The output is a few lines, so the pipes can't fill while we poll.
        while child.try_wait()?.is_none() {
            if started.elapsed() >= LIST_DEVICES_TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let out = child.wait_with_output()?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok(Some(text))
    });
    match run.await {
        Ok(Ok(Some(text))) => text,
        Ok(Ok(None)) => {
            log::warn!(
                "llama-server --list-devices did not finish in {} s",
                LIST_DEVICES_TIMEOUT.as_secs()
            );
            String::new()
        }
        Ok(Err(e)) => {
            log::warn!("llama-server --list-devices failed: {e}");
            String::new()
        }
        Err(e) => {
            log::warn!("llama-server --list-devices task failed: {e}");
            String::new()
        }
    }
}

fn spawn(
    exe: &Path,
    args: &[String],
    port: u16,
    api_key: String,
    log_path: &Path,
) -> Result<Running, StartFailure> {
    let log = File::create(log_path)
        .map_err(|e| StartFailure::new(format!("create {}: {e}", log_path.display()), None))?;
    let log_err = log
        .try_clone()
        .map_err(|e| StartFailure::new(format!("log handle: {e}"), None))?;
    let mut command = server_command(exe, args, &api_key);
    command.stdin(Stdio::null()).stdout(log).stderr(log_err);
    hide_window(&mut command);
    let child = command.spawn().map_err(|e| {
        StartFailure::new(
            format!("could not start {}: {e}", exe.display()),
            Some(BadAsset::Server),
        )
    })?;

    #[cfg(windows)]
    let job = match job::Job::kill_on_close(&child) {
        Ok(job) => Some(job),
        Err(e) => {
            log::warn!(
                "llama-server is not in a kill-on-close job, so a crash may leave it running: {e}"
            );
            None
        }
    };
    Ok(Running {
        child,
        port,
        api_key,
        #[cfg(windows)]
        _job: job,
    })
}

async fn wait_healthy(
    running: &mut Running,
    client: &reqwest::Client,
    log_path: &Path,
) -> Result<(), StartFailure> {
    let url = format!("http://127.0.0.1:{}/health", running.port);
    let started = Instant::now();
    loop {
        if let Some(status) = running.exited() {
            let log = std::fs::read_to_string(log_path).unwrap_or_default();
            return Err(StartFailure::new(
                format!(
                    "llama-server exited ({status}) before it was ready: {}",
                    tail(&log, 6)
                ),
                blame(status.code(), &log),
            ));
        }
        if let Ok(response) = client.get(&url).send().await {
            if response.status().is_success() {
                log::info!(
                    "llama-server healthy after {} ms",
                    started.elapsed().as_millis()
                );
                return Ok(());
            }
        }
        if started.elapsed() >= HEALTH_TIMEOUT {
            let log = std::fs::read_to_string(log_path).unwrap_or_default();
            return Err(StartFailure::new(
                format!(
                    "llama-server was not ready after {} s: {}",
                    HEALTH_TIMEOUT.as_secs(),
                    tail(&log, 6)
                ),
                None,
            ));
        }
        tokio::time::sleep(HEALTH_POLL).await;
    }
}

/// Sends the cleanup system prompt once, so its tokens sit in the server's
/// prompt cache and the first real cleanup only processes the transcript
/// (the benchmark measured about 0.3 s otherwise). A failure only warns.
async fn warm_up(running: &Running) {
    let started = Instant::now();
    let body = serde_json::json!({
        "messages": [
            { "role": "system", "content": super::prompt::cleanup_system_prompt() },
            { "role": "user", "content": "um hello" }
        ],
        "temperature": 0,
        "max_tokens": 8,
        "chat_template_kwargs": { "enable_thinking": false }
    });
    let sent = match http_client(WARM_UP_TIMEOUT) {
        Ok(client) => client
            .post(format!("{}/chat/completions", running.base_url()))
            .bearer_auth(running.api_key())
            .json(&body)
            .send()
            .await
            .and_then(|r| r.error_for_status()),
        Err(e) => Err(e),
    };
    match sent {
        Ok(_) => log::info!(
            "llama-server warm-up done in {} ms",
            started.elapsed().as_millis()
        ),
        Err(e) => log::warn!("llama-server warm-up failed (the first cleanup will be slower): {e}"),
    }
}

/// The last `n` non-empty lines of a log, joined, for an error message.
fn tail(log: &str, n: usize) -> String {
    let lines: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join(" | ")
}

#[cfg(windows)]
mod job {
    //! A Windows Job Object that kills its processes when its last handle
    //! closes, which also happens when the app crashes.

    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);

    // The handle is only closed, once, in Drop.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn kill_on_close(child: &Child) -> windows::core::Result<Self> {
            // SAFETY: plain Win32 calls on a handle we own; `info` outlives
            // the call that reads it.
            unsafe {
                let job = Job(CreateJobObjectW(None, PCWSTR::null())?);
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )?;
                AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
                Ok(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateJobObjectW and is closed once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `llama-server --list-devices` on the development laptop (b12927).
    const LAPTOP_DEVICES: &str = "Available devices:\r\n  Vulkan0: AMD Radeon (TM) 860M Graphics (16394 MiB, 15574 MiB free)\r\n  Vulkan1: NVIDIA GeForce RTX 5070 Laptop GPU (7891 MiB, 7123 MiB free)\r\n";

    #[test]
    fn server_args_pin_the_benchmarked_flags_and_the_device() {
        let model = Path::new(r"C:\data\cleanup\model.gguf");
        assert_eq!(
            server_args(model, 51234, Some(1)),
            [
                "-m",
                r"C:\data\cleanup\model.gguf",
                "--host",
                "127.0.0.1",
                "--port",
                "51234",
                "-ngl",
                "99",
                "-c",
                "2048",
                "-np",
                "1",
                "--no-webui",
                "--jinja",
                "--reasoning",
                "off",
                "--no-slots",
                "--temp",
                "0",
                "--n-predict",
                "800",
                "--device",
                "Vulkan1",
            ]
        );
    }

    #[test]
    fn server_args_without_a_device_leave_device_out() {
        let args = server_args(Path::new("m.gguf"), 8080, None);
        assert!(!args.iter().any(|a| a == "--device"), "{args:?}");
        assert_eq!(args.len(), 21);
    }

    #[test]
    fn each_start_gets_a_fresh_32_hex_key() {
        let (a, b) = (new_api_key().unwrap(), new_api_key().unwrap());
        assert_eq!(a.len(), 32, "{a}");
        assert!(a.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')), "{a}");
        assert_ne!(a, b);
    }

    /// Another process can read a command line, but not the environment.
    #[test]
    fn the_key_goes_through_the_environment_not_the_command_line() {
        let key = "secret0123456789";
        let args = server_args(Path::new("m.gguf"), 8080, Some(1));
        let command = server_command(Path::new("llama-server.exe"), &args, key);
        assert!(
            !command
                .get_args()
                .any(|a| a.to_string_lossy().contains(key)),
            "{:?}",
            command.get_args().collect::<Vec<_>>()
        );
        assert!(!command.get_args().any(|a| a == "--api-key"));
        let env: Vec<_> = command.get_envs().collect();
        assert!(
            env.contains(&(
                std::ffi::OsStr::new("LLAMA_API_KEY"),
                Some(std::ffi::OsStr::new(key))
            )),
            "{env:?}"
        );
    }

    #[test]
    fn the_transcription_gpu_is_found_by_name() {
        assert_eq!(
            vulkan_device_index(LAPTOP_DEVICES, "NVIDIA GeForce RTX 5070 Laptop GPU"),
            Some(1)
        );
        assert_eq!(
            vulkan_device_index(LAPTOP_DEVICES, "AMD Radeon (TM) 860M Graphics"),
            Some(0)
        );
    }

    #[test]
    fn an_unknown_or_missing_gpu_matches_nothing() {
        assert_eq!(
            vulkan_device_index(LAPTOP_DEVICES, "NVIDIA GeForce RTX 5070"),
            None
        );
        assert_eq!(vulkan_device_index(LAPTOP_DEVICES, ""), None);
        assert_eq!(
            vulkan_device_index("", "NVIDIA GeForce RTX 5070 Laptop GPU"),
            None
        );
        assert_eq!(
            vulkan_device_index("Available devices:\n", "AMD Radeon (TM) 860M Graphics"),
            None
        );
    }

    #[test]
    fn without_a_name_match_the_nvidia_gpu_is_chosen() {
        let rtx = Some(1);
        assert_eq!(
            choose_vulkan_device(LAPTOP_DEVICES, None),
            rtx,
            "CPU transcription"
        );
        assert_eq!(
            choose_vulkan_device(LAPTOP_DEVICES, Some("Some Other GPU")),
            rtx
        );
        assert_eq!(choose_vulkan_device(LAPTOP_DEVICES, Some("")), rtx);
        // An exact match still wins, even over NVIDIA.
        assert_eq!(
            choose_vulkan_device(LAPTOP_DEVICES, Some("AMD Radeon (TM) 860M Graphics")),
            Some(0)
        );
    }

    #[test]
    fn without_nvidia_or_a_listing_no_device_is_chosen() {
        let amd_only = "Available devices:\n  \
                        Vulkan0: AMD Radeon (TM) 860M Graphics (16394 MiB, 15574 MiB free)\n";
        assert_eq!(choose_vulkan_device(amd_only, None), None);
        assert_eq!(choose_vulkan_device(amd_only, Some("RTX 5070")), None);
        assert_eq!(choose_vulkan_device("", None), None);
    }

    #[test]
    fn a_missing_dll_blames_the_server() {
        let dll_not_found = 0xC000_0135_u32 as i32;
        assert_eq!(blame(Some(dll_not_found), ""), Some(BadAsset::Server));
    }

    #[test]
    fn a_bad_gguf_blames_the_model_but_out_of_memory_does_not() {
        // Captured from b12927 on a truncated copy of the cleanup model.
        let bad =
            "0.00.211.724 E llama_model_load: error loading model: tensor 'token_embd.weight' \
                   data is not within the file bounds, model is corrupted or incomplete\n\
                   0.00.211.739 E llama_model_load_from_file_impl: failed to load model\n\
                   0.00.211.883 E common_fit_params: encountered an error while trying to fit \
                   params to free device memory: failed to load model\n\
                   0.00.239.164 E srv    load_model: failed to load model, 'trunc.gguf'\n\
                   0.00.240.372 E srv  server_run_i: exiting due to model loading error";
        assert_eq!(blame(Some(1), bad), Some(BadAsset::Model));
        let oom = "ggml_vulkan: Device memory allocation of size 2400000000 failed.\n\
                   llama_model_load: error loading model: unable to allocate Vulkan1 buffer\n\
                   srv    load_model: failed to load model, 'm.gguf'";
        assert_eq!(blame(Some(1), oom), None);
        let vulkan_oom = "llama_model_load: error loading model: \
                          vk::Device::allocateMemory: ErrorOutOfDeviceMemory";
        assert_eq!(blame(Some(1), vulkan_oom), None);
        // A log that merely reports what it allocated is not out of memory.
        let allocated = "load_tensors: allocated 2375.91 MiB on Vulkan1\n\
                         llama_model_load: error loading model: tensor data is not within the file bounds";
        assert_eq!(blame(Some(1), allocated), Some(BadAsset::Model));
        assert_eq!(
            blame(Some(1), "main: exiting due to HTTP server error"),
            None
        );
        assert_eq!(blame(None, ""), None);
    }

    /// The job, not this process, is what kills the child: closing it is
    /// what happens when the app exits or crashes.
    #[cfg(windows)]
    #[test]
    fn closing_the_job_kills_the_child() {
        let mut child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let job = job::Job::kill_on_close(&child).unwrap();
        assert!(child.try_wait().unwrap().is_none());

        drop(job);

        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "child survived its job");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// On-device: start the real server from verified assets in the app data
    /// directory, check `/health` and the warm-up, then stop it. Run with
    /// `LOCAL_VOICE_DATA=<app data dir> LOCAL_VOICE_GPU=<transcription GPU name>
    ///  cargo test --lib cleanup_server_on_device -- --ignored --nocapture`.
    /// `LOCAL_VOICE_HOLD_SECS=<n>` keeps it running that long before stopping,
    /// so killing the test process can show the job takes the server down.
    #[tokio::test]
    #[ignore]
    async fn cleanup_server_on_device() {
        use crate::assets::ensure_in;
        use crate::cleanup::{CLEANUP_MODEL, LLAMA_SERVER};

        let _ = env_logger_for_tests();
        let base = PathBuf::from(std::env::var("LOCAL_VOICE_DATA").expect("set LOCAL_VOICE_DATA"));
        let gpu = std::env::var("LOCAL_VOICE_GPU").ok();
        // Verified copies are already there, so these return without a download.
        let server_dir = ensure_in(&base, &LLAMA_SERVER, |_, _| panic!("downloading"))
            .await
            .unwrap();
        let model = ensure_in(&base, &CLEANUP_MODEL, |_, _| panic!("downloading"))
            .await
            .unwrap();
        let log_path = base.join("cleanup").join("llama-server-test.log");

        let started = Instant::now();
        let listed = list_devices(&exe_path(&server_dir)).await;
        let device = choose_vulkan_device(&listed, gpu.as_deref()).expect("a GPU for cleanup");
        let running = start(&server_dir, &model, device, &log_path)
            .await
            .unwrap_or_else(|e| panic!("start failed: {e:?}"));
        println!(
            "start -> {} (pid {}) in {} ms",
            running.base_url(),
            running.pid(),
            started.elapsed().as_millis()
        );

        let health = http_client(Duration::from_secs(5))
            .unwrap()
            .get(format!("http://127.0.0.1:{}/health", running.port))
            .send()
            .await
            .unwrap();
        println!("GET /health -> {}", health.status());
        assert!(health.status().is_success());

        let client = http_client(Duration::from_secs(30)).unwrap();
        let chat = format!("{}/chat/completions", running.base_url());
        let body = serde_json::json!({
            "messages": [
                { "role": "system", "content": crate::cleanup::prompt::cleanup_system_prompt() },
                { "role": "user", "content": "um so we should we should ship it on monday" }
            ],
            "temperature": 0,
            "max_tokens": 64,
            "chat_template_kwargs": { "enable_thinking": false }
        });
        let without = client.post(&chat).json(&body).send().await.unwrap();
        println!(
            "POST /v1/chat/completions without key -> {}",
            without.status()
        );
        assert_eq!(without.status(), reqwest::StatusCode::UNAUTHORIZED);
        let slots = client
            .get(format!("http://127.0.0.1:{}/slots", running.port))
            .bearer_auth(running.api_key())
            .send()
            .await
            .unwrap();
        println!("GET /slots with key -> {}", slots.status());
        assert!(!slots.status().is_success());
        let timed = Instant::now();
        let with = client
            .post(&chat)
            .bearer_auth(running.api_key())
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = with.status();
        let reply: serde_json::Value = with.json().await.unwrap();
        println!(
            "POST /v1/chat/completions with key -> {status} in {} ms: {}",
            timed.elapsed().as_millis(),
            reply["choices"][0]["message"]["content"]
        );
        assert!(status.is_success());

        let log = std::fs::read_to_string(&log_path).unwrap();
        for line in log.lines().filter(|l| {
            l.contains("Vulkan")
                || l.contains("offloaded")
                || l.contains("prompt")
                || l.contains("slot")
        }) {
            println!("log: {line}");
        }

        if let Some(secs) = std::env::var("LOCAL_VOICE_HOLD_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
        {
            println!("holding for {secs} s (pid {})", running.pid());
            tokio::time::sleep(Duration::from_secs(secs)).await;
        }
        let pid = running.pid();
        drop(running);
        println!("stopped pid {pid}");
    }

    fn env_logger_for_tests() -> Result<(), log::SetLoggerError> {
        struct Stdout;
        impl log::Log for Stdout {
            fn enabled(&self, m: &log::Metadata) -> bool {
                m.level() <= log::Level::Info
            }
            fn log(&self, r: &log::Record) {
                if self.enabled(r.metadata()) {
                    println!("[{}] {}", r.level(), r.args());
                }
            }
            fn flush(&self) {}
        }
        log::set_logger(Box::leak(Box::new(Stdout)))
            .map(|()| log::set_max_level(log::LevelFilter::Info))
    }
}

//! Capture of one program's audio, and its process tree, by WASAPI process loopback (spec
//! 2026-12-08-stickers-videos-design.md §5.5 step 4).
//!
//! Rules this file enforces:
//!
//! - **One program.** [`Capture::start`] activates `VAD\Process_Loopback` for a pid with
//!   `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE`: the browser's main process and its
//!   direct children (its audio service among them), nothing else on the machine.
//! - **The engine's format.** 16 kHz, mono, 32-bit float, converted by the engine
//!   (`AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`). Float keeps a session at 1e-4 as good as at full
//!   volume; 16-bit would not.
//! - **Gain.** Every sample is multiplied by [`GAIN`] and clamped to ±1 ([`apply_gain`]),
//!   undoing the 1e-4 the session plays at while the app listens.
//! - **20 ms windows.** Samples are taken in windows of [`WINDOW`]; each window's RMS level in
//!   dBFS ([`rms_dbfs`]) goes on [`Capture::levels`] for the stop rules, and its samples onto
//!   the buffer [`Capture::stop`] returns.
//! - **No version check.** Before Windows 10 build 19041 the activation itself fails, which
//!   gives [`CaptureError::Unsupported`]; the listen then changes nothing (§5.5 step 1).
//! - **One thread owns it.** `voice-notes-capture` starts COM multithreaded, activates,
//!   initializes, reads and releases everything; the completion handler only signals, and
//!   `GetActivateResult` runs on that thread. [`DeviceWatch`] is created and dropped on one MTA
//!   thread of the caller's.
//! - **Fixed codes.** Failures are [`CaptureError`] codes and fixed log strings, never an
//!   HRESULT's text, a pid or a sample.
//!
//! Off Windows, [`Capture::start`] gives [`CaptureError::Unsupported`] and
//! [`DeviceWatch::start`] `None`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::thread::JoinHandle;

use log::warn;

/// What every captured sample is multiplied by: the session plays at
/// [`QUIET`](crate::voice_notes::volume::QUIET), 1e-4, and the capture follows it.
pub(crate) const GAIN: f32 = 1e4;

/// The capture's sample rate, in Hz.
pub(crate) const RATE: u32 = 16_000;

/// Samples in one level window: 20 ms.
pub(crate) const WINDOW: usize = RATE as usize / 50;

/// The level of silence, and the floor of [`rms_dbfs`].
const FLOOR_DBFS: f32 = -120.0;

/// Multiplies every sample by [`GAIN`] and clamps it to ±1.
pub(crate) fn apply_gain(samples: &mut [f32]) {
    for sample in samples {
        *sample = (*sample * GAIN).clamp(-1.0, 1.0);
    }
}

/// The RMS level of `window` in dBFS; −120 for silence or an empty window.
pub(crate) fn rms_dbfs(window: &[f32]) -> f32 {
    if window.is_empty() {
        return FLOOR_DBFS;
    }
    let mean_square = window.iter().map(|s| s * s).sum::<f32>() / window.len() as f32;
    (10.0 * mean_square.log10()).max(FLOOR_DBFS)
}

/// Why a capture didn't start. Fixed codes, no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CaptureError {
    /// No process loopback here (before Windows 10 build 19041, or not Windows).
    Unsupported,
    /// The activation gave no audio client.
    Activation,
    /// The audio client refused the format or the stream.
    Initialize,
}

/// A running capture of one program's audio. Dropping it stops it.
pub(crate) struct Capture {
    stop: Arc<AtomicBool>,
    levels: Receiver<f32>,
    thread: Option<JoinHandle<Vec<f32>>>,
}

impl Capture {
    /// Starts capturing `pid` and its direct children, once the stream runs.
    pub(crate) fn start(pid: u32) -> Result<Capture, CaptureError> {
        #[cfg(windows)]
        return wasapi::start(pid);
        #[cfg(not(windows))]
        {
            let _ = pid;
            Err(CaptureError::Unsupported)
        }
    }

    /// Each 20 ms window's level in dBFS, after the gain, in order.
    pub(crate) fn levels(&self) -> &Receiver<f32> {
        &self.levels
    }

    /// Stops the capture and gives every sample captured, after the gain.
    pub(crate) fn stop(mut self) -> Vec<f32> {
        self.finish()
    }

    fn finish(&mut self) -> Vec<f32> {
        self.stop.store(true, Ordering::SeqCst);
        let Some(thread) = self.thread.take() else {
            return Vec::new();
        };
        thread.join().unwrap_or_else(|_| {
            warn!("voice notes: capture: the capture thread panicked");
            Vec::new()
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Collects samples into 20 ms windows: gain, level, then the buffer.
struct Windows {
    pending: Vec<f32>,
    samples: Vec<f32>,
}

impl Windows {
    fn new() -> Self {
        Windows {
            pending: Vec::with_capacity(WINDOW),
            samples: Vec::new(),
        }
    }

    /// Adds `incoming` samples; `emit` gets the level of each window completed.
    fn push(&mut self, mut incoming: &[f32], emit: &mut impl FnMut(f32)) {
        while !incoming.is_empty() {
            let take = (WINDOW - self.pending.len()).min(incoming.len());
            self.pending.extend_from_slice(&incoming[..take]);
            incoming = &incoming[take..];
            if self.pending.len() == WINDOW {
                apply_gain(&mut self.pending);
                emit(rms_dbfs(&self.pending));
                self.samples.append(&mut self.pending);
            }
        }
    }

    /// Adds `count` samples of silence.
    fn push_silence(&mut self, count: usize, emit: &mut impl FnMut(f32)) {
        let zeros = [0.0f32; WINDOW];
        let mut left = count;
        while left > 0 {
            let take = left.min(WINDOW);
            self.push(&zeros[..take], emit);
            left -= take;
        }
    }
}

/// Watches for a change of the default output device (render, console role).
#[cfg(not(windows))]
pub(crate) struct DeviceWatch;

#[cfg(not(windows))]
impl DeviceWatch {
    pub(crate) fn start() -> Option<DeviceWatch> {
        None
    }

    pub(crate) fn changed(&self) -> bool {
        false
    }
}

#[cfg(windows)]
pub(crate) use wasapi::DeviceWatch;

#[cfg(windows)]
mod wasapi {
    use std::mem::{size_of, ManuallyDrop};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender, SyncSender};
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    use log::warn;
    use windows::core::{implement, IUnknown, Interface, Ref, Result, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY};
    use windows::Win32::Media::Audio::{
        eConsole, eRender, ActivateAudioInterfaceAsync, EDataFlow, ERole,
        IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
        IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
        AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, DEVICE_STATE,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        WAVEFORMATEX,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, BLOB, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;

    use super::{Capture, CaptureError, Windows, RATE};

    /// `WAVE_FORMAT_IEEE_FLOAT`, from `mmreg.h` (the `windows` crate has it only under the
    /// large `Win32_Media_Multimedia` feature).
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    /// The longest wait for the activation to complete.
    const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(2);
    /// The stream's buffer, in 100 ns units: 200 ms, room for any scheduling hiccup.
    const BUFFER_HNS: i64 = 2_000_000;
    /// How often the reading loop looks at the stop flag when no packet arrives, in ms.
    const POLL_MS: u32 = 100;

    pub(super) fn start(pid: u32) -> std::result::Result<Capture, CaptureError> {
        let stop = Arc::new(AtomicBool::new(false));
        let (levels_tx, levels) = mpsc::channel();
        let (ready_tx, ready) = mpsc::sync_channel(1);
        let thread_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("voice-notes-capture".into())
            .spawn(move || {
                catch_unwind(AssertUnwindSafe(|| {
                    run(pid, &thread_stop, &ready_tx, &levels_tx)
                }))
                .unwrap_or_else(|_| {
                    warn!("voice notes: capture: the capture thread panicked");
                    Vec::new()
                })
            })
            .map_err(|_| CaptureError::Activation)?;
        // The thread answers once the stream runs or setup failed; a panic drops the sender.
        match ready.recv() {
            Ok(Ok(())) => Ok(Capture {
                stop,
                levels,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err(CaptureError::Activation)
            }
        }
    }

    /// The capture thread: COM up, the stream set up and reported on `ready`, then reading
    /// until `stop`.
    fn run(
        pid: u32,
        stop: &AtomicBool,
        ready: &SyncSender<std::result::Result<(), CaptureError>>,
        levels: &Sender<f32>,
    ) -> Vec<f32> {
        // SAFETY: this thread is ours; balanced below once every COM object is dropped.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_err()
        {
            let _ = ready.send(Err(CaptureError::Activation));
            return Vec::new();
        }
        let samples = match Stream::open(pid) {
            Ok(stream) => {
                let _ = ready.send(Ok(()));
                stream.read_until(stop, levels)
            }
            Err(error) => {
                let _ = ready.send(Err(error));
                Vec::new()
            }
        };
        // SAFETY: balances CoInitializeEx; the stream and its objects are dropped.
        unsafe { CoUninitialize() };
        samples
    }

    /// A started process-loopback stream and the event its packets signal.
    struct Stream {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        event: Event,
    }

    impl Stream {
        fn open(pid: u32) -> std::result::Result<Stream, CaptureError> {
            // Created first, so that on every path it is closed after the client is released.
            // SAFETY: a plain unnamed auto-reset event, closed by `Event`.
            let event = Event(
                unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                    .map_err(|_| CaptureError::Initialize)?,
            );
            let client = activate(pid)?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
                nChannels: 1,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 4,
                nBlockAlign: 4,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            // SAFETY: valid COM interfaces; `format` outlives the call; the event outlives the
            // client.
            unsafe {
                client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK
                            | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                        BUFFER_HNS,
                        0,
                        &format,
                        None,
                    )
                    .map_err(|_| CaptureError::Initialize)?;
                client
                    .SetEventHandle(event.0)
                    .map_err(|_| CaptureError::Initialize)?;
                let capture = client
                    .GetService::<IAudioCaptureClient>()
                    .map_err(|_| CaptureError::Initialize)?;
                client.Start().map_err(|_| CaptureError::Initialize)?;
                Ok(Stream {
                    client,
                    capture,
                    event,
                })
            }
        }

        /// Reads packets on the event into windows until `stop`, or until the stream fails
        /// (its device gone, say), then stops the stream.
        fn read_until(self, stop: &AtomicBool, levels: &Sender<f32>) -> Vec<f32> {
            let mut windows = Windows::new();
            let mut emit = |level: f32| {
                let _ = levels.send(level);
            };
            while !stop.load(Ordering::SeqCst) {
                // SAFETY: an event handle owned by `self`.
                let _ = unsafe { WaitForSingleObject(self.event.0, POLL_MS) };
                if self.drain(&mut windows, &mut emit).is_err() {
                    warn!("voice notes: capture: the stream failed");
                    break;
                }
            }
            // SAFETY: a valid, started client.
            let _ = unsafe { self.client.Stop() };
            windows.samples
        }

        /// Takes every packet waiting.
        fn drain(&self, windows: &mut Windows, emit: &mut impl FnMut(f32)) -> Result<()> {
            // SAFETY: valid COM interfaces; the buffer is read only between `GetBuffer` and
            // `ReleaseBuffer`, as `frames` mono f32 samples (the format initialized above).
            unsafe {
                while self.capture.GetNextPacketSize()? > 0 {
                    let mut data = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    self.capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    if silent || data.is_null() {
                        windows.push_silence(frames as usize, emit);
                    } else {
                        let packet = std::slice::from_raw_parts(
                            data.cast::<f32>().cast_const(),
                            frames as usize,
                        );
                        windows.push(packet, emit);
                    }
                    self.capture.ReleaseBuffer(frames)?;
                }
            }
            Ok(())
        }
    }

    /// An event handle, closed on drop.
    struct Event(HANDLE);

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: created by `CreateEventW` and owned here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Activates process loopback on `pid` and its tree, waiting for the completion on this
    /// thread and fetching the client here.
    fn activate(pid: u32) -> std::result::Result<IAudioClient, CaptureError> {
        let params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        // Never dropped: `PROPVARIANT`'s `Drop` (`PropVariantClear`) would free the blob, which
        // points at `params` on this stack, and corrupt the heap.
        let mut blob = ManuallyDrop::new(PROPVARIANT::default());
        // SAFETY: writes the `VT_BLOB` arm of a zeroed PROPVARIANT; it points at `params`,
        // which outlives the activation call.
        unsafe {
            let inner = &mut *blob.Anonymous.Anonymous;
            inner.vt = VT_BLOB;
            inner.Anonymous.blob = BLOB {
                cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                pBlobData: (&raw const params).cast_mut().cast(),
            };
        }
        let (done_tx, done) = mpsc::sync_channel(1);
        let handler: IActivateAudioInterfaceCompletionHandler = Activated { done: done_tx }.into();
        // SAFETY: valid arguments; `blob` and `params` outlive the call, and the operation
        // keeps its own reference to the handler.
        let operation = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&raw const *blob),
                &handler,
            )
        }
        .map_err(|_| CaptureError::Unsupported)?;
        if done.recv_timeout(ACTIVATION_TIMEOUT).is_err() {
            return Err(CaptureError::Activation);
        }
        let mut result = HRESULT(0);
        let mut activated: Option<IUnknown> = None;
        // SAFETY: the operation completed; both out-pointers are valid.
        unsafe { operation.GetActivateResult(&mut result, &mut activated) }
            .map_err(|_| CaptureError::Activation)?;
        // A failed activation is what builds before 19041 give.
        result.ok().map_err(|_| CaptureError::Unsupported)?;
        activated
            .and_then(|unknown| unknown.cast::<IAudioClient>().ok())
            .ok_or(CaptureError::Activation)
    }

    /// The completion handler: only signals, on whatever thread Windows calls it. Agile, as
    /// `ActivateAudioInterfaceAsync` requires (`#[implement]` objects are).
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Activated {
        done: SyncSender<()>,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
        fn ActivateCompleted(
            &self,
            _operation: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
        ) -> Result<()> {
            let _ = catch_unwind(AssertUnwindSafe(|| self.done.try_send(())));
            Ok(())
        }
    }

    /// Watches for a change of the default output device (render, console role). Created
    /// and dropped on the same MTA thread; dropping it unregisters.
    pub(crate) struct DeviceWatch {
        enumerator: IMMDeviceEnumerator,
        client: IMMNotificationClient,
        changed: Arc<AtomicBool>,
    }

    impl DeviceWatch {
        /// `None` when the notification can't be registered.
        pub(crate) fn start() -> Option<DeviceWatch> {
            let changed = Arc::new(AtomicBool::new(false));
            let client: IMMNotificationClient = DefaultDevice {
                changed: Arc::clone(&changed),
            }
            .into();
            // SAFETY: plain COM creation and registration on a thread that started COM;
            // unregistered in `Drop`.
            unsafe {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                enumerator
                    .RegisterEndpointNotificationCallback(&client)
                    .ok()?;
                Some(DeviceWatch {
                    enumerator,
                    client,
                    changed,
                })
            }
        }

        /// Whether the default output device changed since [`DeviceWatch::start`].
        pub(crate) fn changed(&self) -> bool {
            self.changed.load(Ordering::SeqCst)
        }
    }

    impl Drop for DeviceWatch {
        fn drop(&mut self) {
            // SAFETY: registered by `start`.
            let _ = unsafe {
                self.enumerator
                    .UnregisterEndpointNotificationCallback(&self.client)
            };
        }
    }

    #[implement(IMMNotificationClient)]
    struct DefaultDevice {
        changed: Arc<AtomicBool>,
    }

    impl IMMNotificationClient_Impl for DefaultDevice_Impl {
        fn OnDeviceStateChanged(&self, _device: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
            Ok(())
        }

        fn OnDeviceAdded(&self, _device: &PCWSTR) -> Result<()> {
            Ok(())
        }

        fn OnDeviceRemoved(&self, _device: &PCWSTR) -> Result<()> {
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            role: ERole,
            _device: &PCWSTR,
        ) -> Result<()> {
            if flow == eRender && role == eConsole {
                self.changed.store(true, Ordering::SeqCst);
            }
            Ok(())
        }

        fn OnPropertyValueChanged(&self, _device: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_multiplies_and_clamps() {
        let mut samples = [1e-5, 2e-4, -2e-4];
        apply_gain(&mut samples);
        assert!((samples[0] - 0.1).abs() < 1e-6, "{}", samples[0]);
        assert_eq!(samples[1], 1.0);
        assert_eq!(samples[2], -1.0);
    }

    #[test]
    fn rms_of_silence_and_full_scale() {
        assert_eq!(rms_dbfs(&[0.0; 320]), -120.0);
        assert_eq!(rms_dbfs(&[]), -120.0);
        let square: Vec<f32> = (0..320)
            .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        assert!(rms_dbfs(&square).abs() < 0.1, "{}", rms_dbfs(&square));
    }

    #[test]
    fn packets_become_20ms_windows_with_gain() {
        let mut windows = Windows::new();
        let mut levels = Vec::new();
        let mut emit = |level: f32| levels.push(level);
        // Packets that don't line up with windows: 1.5 windows of 1e-5, then 0.5 of silence.
        windows.push(&vec![1e-5; WINDOW + WINDOW / 2], &mut emit);
        windows.push_silence(WINDOW / 2 + 10, &mut emit);
        assert_eq!(levels.len(), 2);
        assert!((levels[0] - -20.0).abs() < 0.1, "{}", levels[0]);
        assert!((levels[1] - -23.0).abs() < 0.1, "{}", levels[1]);
        assert_eq!(windows.samples.len(), 2 * WINDOW);
        assert!((windows.samples[0] - 0.1).abs() < 1e-6);
        assert_eq!(windows.pending.len(), 10);
    }

    /// Captures a quiet tone this test plays itself while its session is turned down to
    /// [`QUIET`]: after the gain it is as loud as at full volume. Run alone with `--exact
    /// --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "device: plays a quiet tone for ~5 s and turns it down"]
    fn loopback_captures_a_child_tone() {
        use crate::voice_notes::volume::{original_of, play_tone_child, Mixer, WasapiMixer, QUIET};
        use std::process::Child;
        use std::time::{Duration, Instant};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

        /// Puts the tone's session back and ends the tone, also when the test fails.
        struct Cleanup {
            child: Child,
            tone: Option<(String, String, f32)>,
        }
        impl Cleanup {
            /// Puts the tone's session back; its volume afterwards.
            fn restore(&mut self) -> Option<f32> {
                let (device, id, volume) = self.tone.take()?;
                WasapiMixer.set_volume(&device, &id, volume);
                session_volume(&id)
            }
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.restore();
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
        fn session_volume(id: &str) -> Option<f32> {
            WasapiMixer
                .sessions()
                .into_iter()
                .find(|s| s.id == id)
                .map(|s| s.volume)
        }

        // SAFETY: the test thread starts COM for the mixer and the device watch.
        assert!(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_ok());
        let mut cleanup = Cleanup {
            child: play_tone_child(5),
            tone: None,
        };
        let pid = cleanup.child.id();
        let deadline = Instant::now() + Duration::from_secs(4);
        let tone = loop {
            if let Some(s) = WasapiMixer.sessions().into_iter().find(|s| s.pid == pid) {
                break s;
            }
            assert!(
                Instant::now() < deadline,
                "the tone's session never appeared"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        cleanup.tone = Some((
            tone.device.clone(),
            tone.id.clone(),
            original_of(tone.volume),
        ));
        assert!(WasapiMixer.set_volume(&tone.device, &tone.id, QUIET));
        let watch = DeviceWatch::start().expect("device watch");

        let capture = Capture::start(pid).expect("capture");
        let volume_while = session_volume(&tone.id);
        std::thread::sleep(Duration::from_secs(1));
        let levels: Vec<f32> = capture.levels().try_iter().collect();
        let samples = capture.stop();
        let restored = cleanup.restore();
        let changed = watch.changed();
        drop(watch);

        let peak = levels.iter().copied().fold(-120.0f32, f32::max);
        println!(
            "{} windows, {} samples; peak window RMS {peak:.1} dBFS; tone session volume \
             while capturing {volume_while:?}, at the end {restored:?}; default device \
             changed: {changed}",
            levels.len(),
            samples.len()
        );
        assert!(volume_while.is_some_and(|v| (v - QUIET).abs() < 1e-6));
        assert!(peak > -50.0, "peak window RMS {peak:.1} dBFS");
        // Windows may still arrive between reading the levels and the stop.
        assert_eq!(samples.len() % WINDOW, 0);
        assert!(samples.len() >= levels.len() * WINDOW);
    }

    /// The spec's §7 device check, run by hand with the owner: captures 5 s of the browser
    /// whose root pid is in `LV_BROWSER_PID` while it plays at normal volume. Turns nothing
    /// down. Prints only the peak level and whether everything was silent. Run alone with
    /// `--exact --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "device: captures a browser the owner names, with the owner"]
    fn loopback_captures_the_browser() {
        let Some(pid) = std::env::var("LV_BROWSER_PID")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
        else {
            println!("LV_BROWSER_PID is not set: skipped");
            return;
        };
        let capture = Capture::start(pid).expect("capture");
        std::thread::sleep(std::time::Duration::from_secs(5));
        let levels: Vec<f32> = capture.levels().try_iter().collect();
        let samples = capture.stop();
        let peak = levels.iter().copied().fold(-120.0f32, f32::max);
        let all_zero = samples.iter().all(|s| *s == 0.0);
        println!("peak window RMS {peak:.1} dBFS; all samples zero: {all_zero}");
    }

    /// Task 12's device check, run by hand with the owner during a listen: captures the
    /// default output device's own loopback (everything it plays, not one program's process
    /// loopback) for `LV_LOOPBACK_SECS` seconds, with no gain, and prints only the peak 20 ms
    /// RMS level in dBFS. Changes nothing. Run alone with `--exact --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "device: captures the default output device, with the owner"]
    fn default_endpoint_loopback_peak() {
        use std::time::{Duration, Instant};
        use windows::Win32::Media::Audio::{
            eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
            MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
        };
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        };

        let Some(secs) = std::env::var("LV_LOOPBACK_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
        else {
            println!("LV_LOOPBACK_SECS is not set: skipped");
            return;
        };
        // SAFETY: COM started on this test's thread; every buffer is read between `GetBuffer`
        // and `ReleaseBuffer` as the 32-bit float mix format checked below; the format is
        // freed with `CoTaskMemFree`.
        let peak = unsafe {
            assert!(CoInitializeEx(None, COINIT_MULTITHREADED).ok().is_ok());
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("enumerator");
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .expect("default output device");
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).expect("audio client");
            let format = client.GetMixFormat().expect("mix format");
            let (bits, channels, rate) = (
                (*format).wBitsPerSample,
                usize::from((*format).nChannels),
                (*format).nSamplesPerSec,
            );
            if bits != 32 {
                CoTaskMemFree(Some(format.cast_const().cast()));
                println!("the mix format is not 32-bit float: skipped");
                return;
            }
            client
                .Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_LOOPBACK,
                    2_000_000,
                    0,
                    format,
                    None,
                )
                .expect("initialize");
            CoTaskMemFree(Some(format.cast_const().cast()));
            let capture: IAudioCaptureClient = client.GetService().expect("capture client");
            client.Start().expect("start");
            let window = rate as usize / 50 * channels;
            let mut pending: Vec<f32> = Vec::with_capacity(window);
            let mut peak = -120.0f32;
            let until = Instant::now() + Duration::from_secs(secs);
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
                while capture.GetNextPacketSize().unwrap_or(0) > 0 {
                    let mut data = std::ptr::null_mut();
                    let mut frames = 0u32;
                    let mut flags = 0u32;
                    if capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .is_err()
                    {
                        break;
                    }
                    let count = frames as usize * channels;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let packet: Vec<f32> = if silent || data.is_null() {
                        vec![0.0; count]
                    } else {
                        std::slice::from_raw_parts(data.cast::<f32>().cast_const(), count).to_vec()
                    };
                    let _ = capture.ReleaseBuffer(frames);
                    for sample in packet {
                        pending.push(sample);
                        if pending.len() == window {
                            peak = peak.max(rms_dbfs(&pending));
                            pending.clear();
                        }
                    }
                }
            }
            let _ = client.Stop();
            peak
        };
        println!("default output device: peak 20 ms RMS {peak:.1} dBFS over {secs} s");
    }
}

//! The listen on the pick's UI Automation worker (`voice-notes-uia`), which started COM
//! multithreaded and holds the elements the pick found: the glue between [`run::listen`] and
//! the app. Every COM object the listen makes (the mixer's, the session watch, the device
//! watch) is created and dropped on this thread; the capture runs on its own.
//!
//! - The listen takes the one [`Owner`] before its checks, so [`listening`] is true from
//!   there; a late listen (its pick abandoned) finds it taken and touches nothing. The pick
//!   hears back ([`Hooks::ready`]) once the checks passed; a cancel asked by then (the app
//!   exiting) ends the listen there, with nothing touched. A listen that stops at its checks
//!   still answers the pick, at the end.
//! - [`listening`] turns false only once the volume is back (or the guard was dropped in a
//!   panic, which restores too).
//! - The module hears [`Msg::Listening`] when the card should show the item, and always one
//!   [`Msg::Listened`] at the end.
//! - For an Instagram message (never Telegram's) the browser's caches are noted as the card
//!   shows it, just before the press, so the copy the press brings can be told apart
//!   (`cached`).
//!
//! [`listening`]: super::listening
//! [`Owner`]: super::Owner

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;

use log::{info, warn};
use tauri::AppHandle;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

use super::cached::{cache_dirs, CacheWatch};
use super::heard::Heard;
use super::run::{self, Frame, Hooks, Interrupt, OnCreated, Page, Plan, SystemClock, Volume};
use super::{requested, ListenEnd, ListenJob, Live, Owner};
use crate::vocabulary::capture::Rect;
use crate::voice_notes::files::App;
use crate::voice_notes::volume::{self, SessionWatch, WasapiMixer};
use crate::voice_notes::{card, frames, Msg};

/// Runs `job` on this worker with `page`, then tells the module how it ended. `reply` answers
/// the pick (`false` when nobody waits for it any more); it is called exactly once.
pub(crate) fn run(app: &AppHandle, job: ListenJob, page: &impl Page, reply: impl FnOnce() -> bool) {
    let started = Instant::now();
    let Some(owner) = Owner::take() else {
        info!("voice notes: listen skipped, another runs or the app is exiting");
        reply();
        card::send(
            app,
            Msg::Listened {
                card_id: job.card_id,
                end: ListenEnd::Cancelled,
            },
        );
        return;
    };
    let reply = Cell::new(Some(reply));
    let ended =
        catch_unwind(AssertUnwindSafe(|| listen(app, &job, page, &reply))).unwrap_or_else(|_| {
            warn!("voice notes: the listen panicked");
            ListenEnd::CouldNotPlay
        });
    drop(owner);
    if let Some(reply) = reply.take() {
        reply();
    }
    let frames = match &ended {
        ListenEnd::Captured { frames, .. } => frames.len(),
        _ => 0,
    };
    info!(
        "voice notes: listen over ({}), {} ms, {frames} frames",
        ended.reason(),
        started.elapsed().as_millis()
    );
    card::send(
        app,
        Msg::Listened {
            card_id: job.card_id,
            end: ended,
        },
    );
}

fn listen<F: FnOnce() -> bool>(
    app: &AppHandle,
    job: &ListenJob,
    page: &impl Page,
    reply: &Cell<Option<F>>,
) -> ListenEnd {
    let (Some(path), Some(exe)) = (volume::journal_path(app), volume::image_path(job.pid)) else {
        return ListenEnd::CouldNotPlay;
    };
    let plan = Plan {
        kind: job.kind,
        pid: job.pid,
        tree: volume::tree_pids(job.pid, &volume::process_pairs()),
        exe,
        area: job.area,
        describe_on: job.describe_on,
        plays_on: job.app == App::Telegram,
    };
    static MIXER: WasapiMixer = WasapiMixer;
    let volume = Volume {
        mixer: &MIXER,
        journal: volume::shared_journal(&path),
        path,
    };
    let hooks = WorkerHooks {
        app,
        job,
        reply,
        browser: Process::open(job.pid),
        exe: plan.exe.clone(),
        cache: RefCell::new(None),
    };
    run::listen(&plan, &volume, &SystemClock, page, &hooks, Live::start)
}

struct WorkerHooks<'a, F> {
    app: &'a AppHandle,
    job: &'a ListenJob,
    reply: &'a Cell<Option<F>>,
    browser: Option<Process>,
    /// The browser's image path.
    exe: String,
    /// The browser's caches as they were before the press (an Instagram message only).
    cache: RefCell<Option<CacheWatch>>,
}

impl<F: FnOnce() -> bool> Hooks for WorkerHooks<'_, F> {
    type Watch = SessionWatch;

    fn ready(&self) -> bool {
        let waited_for = self.reply.take().is_none_or(|reply| reply());
        waited_for && requested() != Some(Interrupt::Cancel)
    }

    fn ensure_guardian(&self) {
        volume::ensure_guardian(self.app);
    }

    fn watch_sessions(&self, exe: &str, on_created: OnCreated) -> Option<SessionWatch> {
        SessionWatch::start(
            vec![exe.to_string()],
            move |device, id, _exe, volume_now| on_created(device, id, volume_now),
        )
    }

    fn listening(&self) {
        let job = self.job;
        // Instagram only: Telegram fetches its media into its own store, never this cache.
        if job.app == App::Instagram {
            let local = std::env::var_os("LOCALAPPDATA").unwrap_or_default();
            let watch = CacheWatch::start(cache_dirs(Path::new(&self.exe), Path::new(&local)));
            if watch.is_none() {
                info!("voice notes: listen: no browser cache found; listening to the end");
            }
            *self.cache.borrow_mut() = watch;
        }
        card::send(
            self.app,
            Msg::Listening {
                card_id: job.card_id,
                kind: job.kind,
                app: job.app,
                anchor: job.anchor,
                since_ms: job.since_ms,
            },
        );
    }

    fn interrupt(&self) -> Option<Interrupt> {
        if let Some(asked) = requested() {
            return Some(asked);
        }
        if crate::tray::dictation_in_progress(self.app) {
            return Some(Interrupt::Dictation);
        }
        self.browser
            .as_ref()
            .is_some_and(Process::exited)
            .then_some(Interrupt::BrowserGone)
    }

    fn cached(&self, length: f64, heard: &Heard) -> Option<Vec<u8>> {
        let copy = self.cache.borrow_mut().as_mut()?.look(length, heard);
        if copy.is_some() {
            info!("voice notes: listen: the browser's copy of the message is whole");
        }
        copy
    }

    fn frame(&self, area_then: Rect, area_now: Option<Rect>) -> Option<Frame> {
        let card = card::card_rect(self.app);
        let look = frames::look(self.job.root, self.job.point, area_then, area_now, card);
        if frames::keep(&look) {
            frames::grab(area_then)
        } else {
            None
        }
    }
}

/// A handle to the browser's process, to notice it exiting.
struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> Option<Process> {
        // SAFETY: a plain open with wait access; closed in `Drop`.
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
            .ok()
            .map(Process)
    }

    fn exited(&self) -> bool {
        // SAFETY: a process handle with SYNCHRONIZE access, owned here; a zero timeout.
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: opened by `open` and owned here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

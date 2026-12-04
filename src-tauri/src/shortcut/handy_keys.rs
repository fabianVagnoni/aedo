//! Handy-keys based keyboard shortcut implementation
//!
//! This module provides an alternative to Tauri's global-shortcut plugin
//! using the handy-keys library for more control over keyboard events.
//!
//! ## Architecture
//!
//! The implementation uses a dedicated manager thread that owns the `HotkeyManager`:
//!
//! ```text
//! ┌─────────────────┐     commands      ┌──────────────────────┐
//! │   Main Thread   │ ───────────────▶ │   Manager Thread     │
//! │                 │   (via channel)   │                      │
//! │ - register()    │                   │ - owns HotkeyManager │
//! │ - unregister()  │                   │ - polls for events   │
//! └─────────────────┘                   │ - dispatches actions │
//!                                       └──────────────────────┘
//! ```
//!
//! This design ensures thread-safety since `HotkeyManager` is only accessed
//! from a single thread. Commands (register/unregister) are sent via an mpsc
//! channel and responses are synchronously awaited.
//!
//! ## Recording Mode
//!
//! For UI key capture, a separate `KeyboardListener` is created on-demand and
//! polled from a dedicated recording thread. Events are emitted to the frontend
//! via Tauri's event system.

use handy_keys::{Hotkey, HotkeyId, HotkeyManager, HotkeyState, Key, KeyEvent, KeyboardListener};
use log::{debug, error, info, warn};
use serde::Serialize;
use specta::Type;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use tauri::{AppHandle, Emitter, Manager};

use crate::settings::{self, get_settings, ShortcutBinding};

use super::handler::handle_shortcut_event;
use crate::transcription_coordinator::is_transcribe_binding;

/// Commands that can be sent to the hotkey manager thread
enum ManagerCommand {
    Register {
        binding_id: String,
        hotkey_string: String,
        response: Sender<Result<(), String>>,
    },
    Unregister {
        binding_id: String,
        response: Sender<Result<(), String>>,
    },
    Shutdown,
}

/// State for the handy-keys shortcut manager
pub struct HandyKeysState {
    /// Channel to send commands to the manager thread (wrapped in Mutex for Sync)
    command_sender: Mutex<Sender<ManagerCommand>>,
    /// Handle to the manager thread (wrapped in Mutex for Sync, allows proper join on drop)
    thread_handle: Mutex<Option<JoinHandle<()>>>,
    /// Recording listener for UI key capture (only active during recording)
    recording_listener: Mutex<Option<KeyboardListener>>,
    /// Flag indicating if we're in recording mode
    is_recording: AtomicBool,
    /// The binding ID being recorded (if any)
    recording_binding_id: Mutex<Option<String>>,
    /// Flag to stop recording loop
    recording_running: Arc<AtomicBool>,
}

/// Key event sent to frontend during recording mode
#[derive(Debug, Clone, Serialize, Type)]
pub struct FrontendKeyEvent {
    /// Currently pressed modifier keys
    pub modifiers: Vec<String>,
    /// The key that was pressed (if any)
    pub key: Option<String>,
    /// Whether this is a key down event
    pub is_key_down: bool,
    /// The full hotkey string (e.g., "option+space")
    pub hotkey_string: String,
}

impl HandyKeysState {
    /// Create a new HandyKeysState
    pub fn new(app: AppHandle) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ManagerCommand>();

        // Start the manager thread
        let app_clone = app.clone();
        // Create the manager here rather than inside the thread so a startup
        // failure (e.g. missing Accessibility permission) reaches the caller,
        // which can then fall back to the Tauri implementation.
        let manager = HotkeyManager::new_with_blocking()
            .map_err(|e| format!("Failed to create HotkeyManager: {e}"))?;
        let thread_handle = thread::spawn(move || {
            Self::manager_thread(cmd_rx, app_clone, manager);
        });

        Ok(Self {
            command_sender: Mutex::new(cmd_tx),
            thread_handle: Mutex::new(Some(thread_handle)),
            recording_listener: Mutex::new(None),
            is_recording: AtomicBool::new(false),
            recording_binding_id: Mutex::new(None),
            recording_running: Arc::new(AtomicBool::new(false)),
        })
    }

    /// The main manager thread - owns the HotkeyManager and processes commands
    fn manager_thread(cmd_rx: Receiver<ManagerCommand>, app: AppHandle, manager: HotkeyManager) {
        info!("handy-keys manager thread started");

        // Maps binding IDs to HotkeyIds and hotkey strings
        let mut binding_to_hotkey: HashMap<String, HotkeyId> = HashMap::new();
        let mut hotkey_to_binding: HashMap<HotkeyId, (String, String)> = HashMap::new(); // (binding_id, hotkey_string)

        // Modifier-only hotkeys (Ctrl+Win) also fire inside chords such as
        // Ctrl+Win+Right, which the hotkey manager can't see. While one is
        // registered (Windows only) this listener observes keys to tell the
        // coordinator a chord is under way. See `sync_key_watch`, `HeldChords`.
        let mut key_watch: Option<KeyboardListener> = None;
        let mut chords: HashSet<Hotkey> = HashSet::new();
        let mut held = HeldChords::default();

        loop {
            // Check for hotkey events (non-blocking)
            while let Some(event) = manager.try_recv() {
                if let Some((binding_id, hotkey_string)) = hotkey_to_binding.get(&event.id) {
                    debug!(
                        "handy-keys event: binding={}, hotkey={}, state={:?}",
                        binding_id, hotkey_string, event.state
                    );
                    let is_pressed = event.state == HotkeyState::Pressed;
                    held.on_hotkey(binding_id, hotkey_string, is_pressed);
                    handle_shortcut_event(&app, binding_id, hotkey_string, is_pressed);
                }
            }

            if let Some(watch) = &key_watch {
                while let Some(key_event) = watch.try_recv() {
                    watch_modifiers(&key_event);
                    if !held.is_chord_key(&key_event) {
                        continue;
                    }
                    if held.holds_dictation() {
                        if let Some(coordinator) =
                            app.try_state::<crate::TranscriptionCoordinator>()
                        {
                            coordinator.notify_other_key();
                        }
                    }
                    if held.holds_read_aloud() {
                        crate::tts::read_aloud::on_other_key(&app);
                    }
                }
            }

            // Check for commands (non-blocking with timeout)
            match cmd_rx.recv_timeout(std::time::Duration::from_millis(10)) {
                Ok(cmd) => match cmd {
                    ManagerCommand::Register {
                        binding_id,
                        hotkey_string,
                        response,
                    } => {
                        let result = Self::do_register(
                            &manager,
                            &mut binding_to_hotkey,
                            &mut hotkey_to_binding,
                            &binding_id,
                            &hotkey_string,
                        );
                        Self::bindings_changed(
                            &hotkey_to_binding,
                            &mut chords,
                            &mut held,
                            &mut key_watch,
                        );
                        let _ = response.send(result);
                    }
                    ManagerCommand::Unregister {
                        binding_id,
                        response,
                    } => {
                        let result = Self::do_unregister(
                            &manager,
                            &mut binding_to_hotkey,
                            &mut hotkey_to_binding,
                            &binding_id,
                        );
                        Self::bindings_changed(
                            &hotkey_to_binding,
                            &mut chords,
                            &mut held,
                            &mut key_watch,
                        );
                        let _ = response.send(result);
                    }
                    ManagerCommand::Shutdown => {
                        info!("handy-keys manager thread shutting down");
                        break;
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // No command, continue
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    info!("Command channel disconnected, shutting down");
                    break;
                }
            }
        }

        info!("handy-keys manager thread stopped");
    }

    /// After a register or unregister: forget held hotkeys that are gone, and
    /// touch the key listener only if the set of chord hotkeys changed (a
    /// re-register of everything must not restart its hook thread).
    fn bindings_changed(
        hotkey_to_binding: &HashMap<HotkeyId, (String, String)>,
        chords: &mut HashSet<Hotkey>,
        held: &mut HeldChords,
        key_watch: &mut Option<KeyboardListener>,
    ) {
        held.retain(|id| hotkey_to_binding.values().any(|(bound, _)| bound == id));
        let now = chord_hotkeys(
            hotkey_to_binding
                .values()
                .map(|(id, hotkey)| (id.as_str(), hotkey.as_str())),
        );
        if now != *chords {
            *chords = now;
            sync_key_watch(key_watch, chords);
        }
    }

    /// Register a hotkey
    fn do_register(
        manager: &HotkeyManager,
        binding_to_hotkey: &mut HashMap<String, HotkeyId>,
        hotkey_to_binding: &mut HashMap<HotkeyId, (String, String)>,
        binding_id: &str,
        hotkey_string: &str,
    ) -> Result<(), String> {
        let hotkey: Hotkey = hotkey_string
            .parse()
            .map_err(|e| format!("Failed to parse hotkey '{}': {}", hotkey_string, e))?;

        let id = manager
            .register(hotkey)
            .map_err(|e| format!("Failed to register hotkey: {}", e))?;

        binding_to_hotkey.insert(binding_id.to_string(), id);
        hotkey_to_binding.insert(id, (binding_id.to_string(), hotkey_string.to_string()));

        debug!(
            "Registered handy-keys shortcut: {} -> {:?}",
            binding_id, hotkey
        );
        Ok(())
    }

    /// Unregister a hotkey
    fn do_unregister(
        manager: &HotkeyManager,
        binding_to_hotkey: &mut HashMap<String, HotkeyId>,
        hotkey_to_binding: &mut HashMap<HotkeyId, (String, String)>,
        binding_id: &str,
    ) -> Result<(), String> {
        if let Some(id) = binding_to_hotkey.remove(binding_id) {
            manager
                .unregister(id)
                .map_err(|e| format!("Failed to unregister hotkey: {}", e))?;
            hotkey_to_binding.remove(&id);
            debug!("Unregistered handy-keys shortcut: {}", binding_id);
        }
        Ok(())
    }

    /// Register a shortcut binding
    pub fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        // An unbound shortcut (empty binding) has nothing to register.
        if super::is_unbound(&binding.id, &binding.current_binding) {
            return Ok(());
        }
        let (tx, rx) = mpsc::channel();
        self.command_sender
            .lock()
            .map_err(|_| "Failed to lock command_sender")?
            .send(ManagerCommand::Register {
                binding_id: binding.id.clone(),
                hotkey_string: binding.current_binding.clone(),
                response: tx,
            })
            .map_err(|_| "Failed to send register command")?;

        rx.recv()
            .map_err(|_| "Failed to receive register response")?
    }

    /// Unregister a shortcut binding
    pub fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        let (tx, rx) = mpsc::channel();
        self.command_sender
            .lock()
            .map_err(|_| "Failed to lock command_sender")?
            .send(ManagerCommand::Unregister {
                binding_id: binding.id.clone(),
                response: tx,
            })
            .map_err(|_| "Failed to send unregister command")?;

        rx.recv()
            .map_err(|_| "Failed to receive unregister response")?
    }

    /// Start recording mode for a specific binding
    pub fn start_recording(&self, app: &AppHandle, binding_id: String) -> Result<(), String> {
        if self.is_recording.load(Ordering::SeqCst) {
            return Err("Already recording".into());
        }

        // Create a new keyboard listener for recording
        let listener = KeyboardListener::new()
            .map_err(|e| format!("Failed to create keyboard listener: {}", e))?;

        {
            let mut recording = self
                .recording_listener
                .lock()
                .map_err(|_| "Failed to lock recording_listener")?;
            *recording = Some(listener);
        }
        {
            let mut binding = self
                .recording_binding_id
                .lock()
                .map_err(|_| "Failed to lock recording_binding_id")?;
            *binding = Some(binding_id);
        }

        self.is_recording.store(true, Ordering::SeqCst);
        self.recording_running.store(true, Ordering::SeqCst);

        // Start a thread to emit key events to the frontend
        let app_clone = app.clone();
        let recording_running = Arc::clone(&self.recording_running);
        thread::spawn(move || {
            Self::recording_loop(app_clone, recording_running);
        });

        debug!("Started handy-keys recording mode");
        Ok(())
    }

    /// Recording loop - emits key events to frontend during recording
    fn recording_loop(app: AppHandle, running: Arc<AtomicBool>) {
        while running.load(Ordering::SeqCst) {
            let event = {
                let state = match app.try_state::<HandyKeysState>() {
                    Some(s) => s,
                    None => break,
                };
                let listener = state.recording_listener.lock().ok();
                listener.as_ref().and_then(|l| l.as_ref()?.try_recv())
            };

            if let Some(key_event) = event {
                // Convert to frontend-friendly format
                let frontend_event = FrontendKeyEvent {
                    modifiers: modifiers_to_strings(key_event.modifiers),
                    key: key_event.key.map(|k| k.to_string().to_lowercase()),
                    is_key_down: key_event.is_key_down,
                    hotkey_string: key_event
                        .as_hotkey()
                        .map(|h| h.to_handy_string())
                        .unwrap_or_default(),
                };

                // Emit to frontend
                if let Err(e) = app.emit("handy-keys-event", &frontend_event) {
                    error!("Failed to emit key event: {}", e);
                }
            } else {
                thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        debug!("Recording loop ended");
    }

    /// Stop recording mode
    pub fn stop_recording(&self) -> Result<(), String> {
        self.is_recording.store(false, Ordering::SeqCst);
        self.recording_running.store(false, Ordering::SeqCst);

        {
            let mut recording = self
                .recording_listener
                .lock()
                .map_err(|_| "Failed to lock recording_listener")?;
            *recording = None;
        }
        {
            let mut binding = self
                .recording_binding_id
                .lock()
                .map_err(|_| "Failed to lock recording_binding_id")?;
            *binding = None;
        }

        debug!("Stopped handy-keys recording mode");
        Ok(())
    }
}

impl Drop for HandyKeysState {
    fn drop(&mut self) {
        // Signal recording to stop
        self.recording_running.store(false, Ordering::SeqCst);
        self.is_recording.store(false, Ordering::SeqCst);

        // Send shutdown command
        if let Ok(sender) = self.command_sender.lock() {
            let _ = sender.send(ManagerCommand::Shutdown);
        }

        // Wait for the manager thread to finish
        if let Ok(mut handle) = self.thread_handle.lock() {
            if let Some(h) = handle.take() {
                let _ = h.join();
            }
        }
    }
}

/// Whether a binding is a modifier-only transcribe or read-aloud hotkey.
/// Unlike a hotkey with its own key, Ctrl+Win also fires inside chords such
/// as Ctrl+Win+Right, and Alt+Win inside Win+Alt+R.
fn is_chord_hotkey(binding_id: &str, hotkey: &str) -> bool {
    (is_transcribe_binding(binding_id) || binding_id == crate::tts::read_aloud::BINDING)
        && hotkey
            .parse::<Hotkey>()
            .is_ok_and(|hotkey| hotkey.key.is_none())
}

/// The modifier-only transcribe and read-aloud hotkeys among
/// `(binding id, hotkey string)` pairs.
fn chord_hotkeys<'a>(bindings: impl IntoIterator<Item = (&'a str, &'a str)>) -> HashSet<Hotkey> {
    bindings
        .into_iter()
        .filter(|(id, hotkey)| is_chord_hotkey(id, hotkey))
        .filter_map(|(_, hotkey)| hotkey.parse::<Hotkey>().ok())
        .collect()
}

/// Whether the observe-only key listener is needed: on Windows (the platform
/// whose default hotkey is modifier-only), while one is registered.
fn should_watch_keys(chords: &HashSet<Hotkey>) -> bool {
    cfg!(target_os = "windows") && !chords.is_empty()
}

/// The modifier-only hotkeys currently held, by binding id, as reported by the
/// manager's own Pressed and Released events.
///
/// The key watcher's own modifier stamp can't say this: the manager swallows
/// the press that completes Ctrl+Win, so the system never sees that key as
/// down, and the watcher (which tracks no swallowed keys) drops it from its
/// modifiers on the next key. The manager's events are the only source that
/// knows the chord completed.
#[derive(Default)]
struct HeldChords(HashSet<String>);

impl HeldChords {
    fn on_hotkey(&mut self, binding_id: &str, hotkey: &str, pressed: bool) {
        if !is_chord_hotkey(binding_id, hotkey) {
            return;
        }
        if pressed {
            self.0.insert(binding_id.to_string());
        } else {
            self.0.remove(binding_id);
        }
    }

    /// Forget bindings that were unregistered while held.
    fn retain(&mut self, mut registered: impl FnMut(&str) -> bool) {
        self.0.retain(|id| registered(id));
    }

    /// A keyboard key going down while one is held is a chord with it. Mouse
    /// buttons and key-ups are not; neither is a key pressed before the hotkey
    /// completed, since nothing is held yet.
    fn is_chord_key(&self, event: &KeyEvent) -> bool {
        let is_mouse_button = matches!(
            event.key,
            Some(Key::MouseLeft | Key::MouseRight | Key::MouseMiddle | Key::MouseX1 | Key::MouseX2)
        );
        !self.0.is_empty() && event.is_key_down && event.key.is_some() && !is_mouse_button
    }

    /// A dictation hotkey is held: a chord key aborts its recording.
    fn holds_dictation(&self) -> bool {
        self.0.iter().any(|id| is_transcribe_binding(id))
    }

    /// The read-aloud hotkey is held: a chord key cancels the tap.
    fn holds_read_aloud(&self) -> bool {
        self.0.contains(crate::tts::read_aloud::BINDING)
    }
}

/// Start or stop the key listener to match the registered hotkeys. Dropping
/// it removes the system hook, so it costs nothing when not needed.
fn sync_key_watch(watch: &mut Option<KeyboardListener>, chords: &HashSet<Hotkey>) {
    match (should_watch_keys(chords), watch.is_some()) {
        (true, false) => match KeyboardListener::new() {
            Ok(listener) => *watch = Some(listener),
            Err(e) => warn!("Cannot watch for chords on modifier-only hotkeys: {e}"),
        },
        (false, true) => {
            *watch = None;
            forget_watched_modifiers();
        }
        _ => {}
    }
}

/// Shift, Alt and Win as the key watcher last saw them change.
///
/// The selection probe must not press Ctrl while the user still holds the
/// Win of Alt+Win: with Win held, that Ctrl completes Ctrl+Win, the manager
/// swallows it and starts a dictation, and the app sees a bare C. The
/// system can't tell the probe Win is held, since the manager swallowed its
/// press (`GetAsyncKeyState` reads it as up). The watcher's hook sees every
/// modifier press and release, swallowed or not.
static WATCHED_MODIFIERS: AtomicU32 = AtomicU32::new(0);

fn watch_modifiers(event: &KeyEvent) {
    if event.changed_modifier.is_some() {
        WATCHED_MODIFIERS.store(event.modifiers.bits(), Ordering::Relaxed);
    }
}

fn forget_watched_modifiers() {
    WATCHED_MODIFIERS.store(0, Ordering::Relaxed);
}

/// Whether the key watcher last saw Shift, Alt or Win held, including one
/// the hotkey manager swallowed. False while no watcher runs.
pub fn non_ctrl_modifiers_watched() -> bool {
    handy_keys::Modifiers::from_bits_truncate(WATCHED_MODIFIERS.load(Ordering::Relaxed))
        .intersects(
            handy_keys::Modifiers::SHIFT | handy_keys::Modifiers::OPT | handy_keys::Modifiers::CMD,
        )
}

/// Convert handy-keys Modifiers to a list of strings
fn modifiers_to_strings(modifiers: handy_keys::Modifiers) -> Vec<String> {
    let mut result = Vec::new();

    if modifiers.contains(handy_keys::Modifiers::CTRL) {
        result.push("ctrl".to_string());
    }
    if modifiers.contains(handy_keys::Modifiers::OPT) {
        #[cfg(target_os = "macos")]
        result.push("option".to_string());
        #[cfg(not(target_os = "macos"))]
        result.push("alt".to_string());
    }
    if modifiers.contains(handy_keys::Modifiers::SHIFT) {
        result.push("shift".to_string());
    }
    if modifiers.contains(handy_keys::Modifiers::CMD) {
        #[cfg(target_os = "macos")]
        result.push("command".to_string());
        #[cfg(not(target_os = "macos"))]
        result.push("super".to_string());
    }
    if modifiers.contains(handy_keys::Modifiers::FN) {
        result.push("fn".to_string());
    }

    result
}

/// Validate a shortcut string for the HandyKeys implementation.
/// HandyKeys is more permissive: allows modifier-only combos and the fn key.
pub fn validate_shortcut(raw: &str) -> Result<(), String> {
    if raw.trim().is_empty() {
        return Err("Shortcut cannot be empty".into());
    }
    // HandyKeys accepts modifier-only, key-only, and modifier+key combos
    // Just verify the string is parseable
    raw.parse::<Hotkey>()
        .map(|_| ())
        .map_err(|e| format!("Invalid shortcut for HandyKeys: {}", e))
}

/// Initialize handy-keys shortcuts
pub fn init_shortcuts(app: &AppHandle) -> Result<(), String> {
    let state = HandyKeysState::new(app.clone())?;

    let default_bindings = settings::get_default_settings().bindings;
    let user_settings = settings::load_or_create_app_settings(app);

    // Register all bindings except cancel (which is dynamic)
    for (id, default_binding) in default_bindings {
        if id == "cancel" {
            continue;
        }
        // Skip post-processing shortcut when the feature is disabled
        if id == "transcribe_with_post_process"
            && !crate::cleanup::local_only::post_process_shortcut_allowed(&user_settings)
        {
            continue;
        }

        let binding = user_settings
            .bindings
            .get(&id)
            .cloned()
            .unwrap_or(default_binding);

        if let Err(e) = state.register(&binding) {
            error!(
                "Failed to register handy-keys shortcut {} during init: {}",
                id, e
            );
        }
    }

    app.manage(state);
    info!("handy-keys shortcuts initialized");
    Ok(())
}

/// Register a shortcut
pub fn register_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;
    state.register(&binding)
}

/// Unregister a shortcut
pub fn unregister_shortcut(app: &AppHandle, binding: ShortcutBinding) -> Result<(), String> {
    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;
    state.unregister(&binding)
}

/// Start key recording mode
#[tauri::command]
#[specta::specta]
pub fn start_handy_keys_recording(app: AppHandle, binding_id: String) -> Result<(), String> {
    let settings = get_settings(&app);
    if settings.keyboard_implementation != settings::KeyboardImplementation::HandyKeys {
        return Err("handy-keys is not the active keyboard implementation".into());
    }

    // While Secure Input is active the tap receives no KeyDown/KeyUp, so the
    // recorder would silently capture just the modifier and overwrite the
    // binding with it (issue #1578). Refuse instead; the frontend maps this
    // marker to a localized explanation, and the noted impact makes the
    // warning banner appear with the full story.
    if crate::secure_input::is_enabled_now() {
        crate::secure_input::note_recorder_blocked(&app);
        return Err("secure-input-active".into());
    }

    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;

    // Suspend every registered shortcut so a combo that overlaps an existing
    // binding can't fire it (or have its keys swallowed) mid-capture.
    super::suspend_all_shortcuts(&app);

    let result = state.start_recording(&app, binding_id);
    if result.is_err() {
        super::resume_all_shortcuts(&app);
    }
    result
}

/// Stop key recording mode
#[tauri::command]
#[specta::specta]
pub fn stop_handy_keys_recording(app: AppHandle) -> Result<(), String> {
    let settings = get_settings(&app);
    if settings.keyboard_implementation != settings::KeyboardImplementation::HandyKeys {
        return Err("handy-keys is not the active keyboard implementation".into());
    }

    let state = app
        .try_state::<HandyKeysState>()
        .ok_or("HandyKeysState not initialized")?;

    // Restore shortcuts from settings regardless of how recording ended.
    // A commit has already registered the new binding via change_binding;
    // re-registering it here fails cleanly and is ignored.
    let result = state.stop_recording();
    super::resume_all_shortcuts(&app);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use handy_keys::Modifiers;

    fn key_event(key: Option<Key>, is_key_down: bool) -> KeyEvent {
        KeyEvent {
            // What the watcher really stamps once the manager has swallowed
            // the Win press: Ctrl only. The filter must not look at it.
            modifiers: Modifiers::CTRL_LEFT,
            key,
            is_key_down,
            changed_modifier: None,
        }
    }

    fn ctrl_win() -> HashSet<Hotkey> {
        chord_hotkeys([("transcribe", "ctrl+super")])
    }

    #[test]
    fn only_modifier_only_transcribe_hotkeys_are_chord_hotkeys() {
        assert!(is_chord_hotkey("transcribe", "ctrl+super"));
        assert!(is_chord_hotkey("transcribe_with_post_process", "alt+shift"));
        assert!(!is_chord_hotkey("transcribe", "ctrl+space"));
        assert!(!is_chord_hotkey("transcribe", "not a hotkey"));
        assert!(!is_chord_hotkey("transcribe", ""));
        assert!(!is_chord_hotkey("cancel", "ctrl+super"));
        assert_eq!(ctrl_win().len(), 1);
        let both = chord_hotkeys([
            ("transcribe", "ctrl+super"),
            ("transcribe_with_post_process", "alt+shift"),
            ("cancel", "escape"),
        ]);
        assert_eq!(both.len(), 2);
    }

    #[test]
    fn keys_are_watched_only_on_windows_and_only_for_modifier_only_hotkeys() {
        assert!(!should_watch_keys(&HashSet::new()));
        assert_eq!(should_watch_keys(&ctrl_win()), cfg!(target_os = "windows"));
    }

    #[test]
    fn a_key_pressed_while_a_chord_hotkey_is_held_is_a_chord() {
        let mut held = HeldChords::default();
        held.on_hotkey("transcribe", "ctrl+super", true);
        assert!(held.is_chord_key(&key_event(Some(Key::RightArrow), true)));
        assert!(held.is_chord_key(&key_event(Some(Key::D), true)));
    }

    #[test]
    fn nothing_is_a_chord_before_the_hotkey_completes_or_after_it_ends() {
        let mut held = HeldChords::default();
        // Win+Right pressed, then Ctrl: the Right went down before Pressed.
        assert!(!held.is_chord_key(&key_event(Some(Key::RightArrow), true)));

        held.on_hotkey("transcribe", "ctrl+super", true);
        held.on_hotkey("transcribe", "ctrl+super", false);
        assert!(!held.is_chord_key(&key_event(Some(Key::RightArrow), true)));
    }

    #[test]
    fn mouse_buttons_key_ups_and_modifier_events_are_not_chords() {
        let mut held = HeldChords::default();
        held.on_hotkey("transcribe", "ctrl+super", true);
        for button in [
            Key::MouseLeft,
            Key::MouseRight,
            Key::MouseMiddle,
            Key::MouseX1,
            Key::MouseX2,
        ] {
            assert!(!held.is_chord_key(&key_event(Some(button), true)));
        }
        assert!(!held.is_chord_key(&key_event(Some(Key::RightArrow), false)));
        assert!(!held.is_chord_key(&key_event(None, true)));
    }

    #[test]
    fn hotkeys_with_their_own_key_never_arm_the_chord_rule() {
        let mut held = HeldChords::default();
        held.on_hotkey("transcribe", "ctrl+space", true);
        held.on_hotkey("cancel", "ctrl+super", true);
        assert!(!held.is_chord_key(&key_event(Some(Key::A), true)));
    }

    /// Local Voice: Alt+Win (read aloud) is modifier-only too, so Win+Alt+R
    /// (Game Bar) must not read aloud on release.
    #[test]
    fn read_aloud_on_alt_win_is_a_chord_hotkey() {
        assert!(is_chord_hotkey("read_aloud", "alt+super"));
        assert!(!is_chord_hotkey("read_aloud", "alt+r"));
        assert_eq!(chord_hotkeys([("read_aloud", "alt+super")]).len(), 1);
    }

    #[test]
    fn a_chord_key_goes_to_the_held_hotkeys_only() {
        let mut held = HeldChords::default();
        held.on_hotkey("read_aloud", "alt+super", true);
        assert!(held.is_chord_key(&key_event(Some(Key::R), true)));
        assert!(held.holds_read_aloud());
        assert!(!held.holds_dictation());

        held.on_hotkey("transcribe", "ctrl+super", true);
        assert!(held.holds_dictation() && held.holds_read_aloud());

        held.on_hotkey("read_aloud", "alt+super", false);
        assert!(held.holds_dictation());
        assert!(!held.holds_read_aloud());
    }

    #[test]
    fn an_unregistered_hotkey_stops_counting_as_held() {
        let mut held = HeldChords::default();
        held.on_hotkey("transcribe", "ctrl+super", true);
        held.retain(|id| id != "transcribe");
        assert!(!held.is_chord_key(&key_event(Some(Key::A), true)));
    }

    #[test]
    fn a_swallowed_win_or_alt_still_counts_as_held() {
        // Alt then Win: the manager swallows Win, so only the watcher sees it.
        watch_modifiers(&KeyEvent {
            modifiers: Modifiers::OPT_LEFT | Modifiers::CMD_LEFT,
            key: None,
            is_key_down: true,
            changed_modifier: Some(Modifiers::CMD_LEFT),
        });
        assert!(non_ctrl_modifiers_watched());
        // Alt up first: Win is still down.
        watch_modifiers(&KeyEvent {
            modifiers: Modifiers::CMD_LEFT,
            key: None,
            is_key_down: false,
            changed_modifier: Some(Modifiers::OPT_LEFT),
        });
        assert!(non_ctrl_modifiers_watched());
        // A plain key's stamp is not a modifier change and is ignored.
        watch_modifiers(&KeyEvent {
            modifiers: Modifiers::empty(),
            key: Some(Key::A),
            is_key_down: true,
            changed_modifier: None,
        });
        assert!(non_ctrl_modifiers_watched());
        // Win up: nothing left but Ctrl, which the probe presses itself.
        watch_modifiers(&KeyEvent {
            modifiers: Modifiers::CTRL_LEFT,
            key: None,
            is_key_down: false,
            changed_modifier: Some(Modifiers::CMD_LEFT),
        });
        assert!(!non_ctrl_modifiers_watched());
        forget_watched_modifiers();
    }
}

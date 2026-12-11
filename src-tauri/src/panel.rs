//! Local Voice: the main window is a small panel above the tray icon, as in
//! Mullvad (spec §5.7). A left click on the icon toggles it; it hides when
//! it loses focus and on Esc. During first run, and whenever there is no
//! tray icon to open it from, it is a normal window instead (see
//! [`window_mode`]).
//!
//! Positions are in physical pixels throughout: the tray reports the icon's
//! rect in them, and the monitor's work area comes in them too, so nothing
//! mixes scales. Only the panel's size is logical, and it is scaled by the
//! monitor it opens on.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, WebviewWindow};

/// The panel's size in logical pixels.
pub const PANEL_SIZE: (f64, f64) = (360.0, 560.0);

/// Space between the panel and the taskbar or the screen's edge, in
/// physical pixels.
const GAP: i32 = 12;

/// A click on the icon this soon after losing focus hid the panel is the
/// click that took the focus: the panel has already hidden for it.
const BLUR_DEBOUNCE: Duration = Duration::from_millis(400);

/// Two clicks this close are a double click (Windows' default).
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How long after losing focus the panel checks where focus went.
const BLUR_SETTLE: Duration = Duration::from_millis(60);

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    fn right(&self) -> i32 {
        self.x + self.width
    }
    fn bottom(&self) -> i32 {
        self.y + self.height
    }
    fn center(&self) -> (i32, i32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }
}

/// A size in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

/// `value` moved into `[low, high]`; `low` wins when the range is empty.
fn clamp(value: i32, low: i32, high: i32) -> i32 {
    value.min(high).max(low)
}

/// Where the panel's top-left corner goes for the tray icon at `tray`, on
/// the monitor whose work area (the screen less the taskbar) is `work`.
/// The panel opens on the work area's side facing the taskbar, centred on
/// the icon, and is kept a [`GAP`] inside the work area.
pub fn panel_position(tray: Rect, panel: Size, work: Rect) -> (i32, i32) {
    let (cx, cy) = tray.center();
    let min_x = work.x + GAP;
    let max_x = work.right() - GAP - panel.width;
    let min_y = work.y + GAP;
    let max_y = work.bottom() - GAP - panel.height;
    let centred_x = clamp(cx - panel.width / 2, min_x, max_x);
    let level_y = clamp(cy - panel.height / 2, min_y, max_y);
    let (x, y) = if tray.y >= work.bottom() {
        (centred_x, max_y)
    } else if tray.bottom() <= work.y {
        (centred_x, min_y)
    } else if tray.x >= work.right() {
        (max_x, level_y)
    } else if tray.right() <= work.x {
        (min_x, level_y)
    } else if tray.y - GAP - panel.height >= work.y {
        // The icon is inside the work area (an auto-hiding taskbar).
        (centred_x, tray.y - GAP - panel.height)
    } else {
        (centred_x, tray.bottom() + GAP)
    };
    // Too big to fit: keep its top-left (and title) on screen.
    (x.max(work.x), y.max(work.y))
}

/// Where the panel goes when there is no icon to open above: the bottom
/// right of the work area, where Windows keeps the tray.
pub fn corner_position(panel: Size, work: Rect) -> (i32, i32) {
    let corner = Rect::new(work.right() - 1, work.bottom(), 1, 1);
    panel_position(corner, panel, work)
}

/// What a left click on the tray icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayClick {
    Show,
    Hide,
    /// The second click of a double click: the panel stays open and takes
    /// focus back from the taskbar.
    Refocus,
    Nothing,
}

/// A click on the icon, with the panel `visible`, `since_shown` after the
/// panel last opened and `since_blur_hid` after losing focus last hid it.
pub fn tray_click(
    visible: bool,
    since_shown: Option<Duration>,
    since_blur_hid: Option<Duration>,
) -> TrayClick {
    let within = |since: Option<Duration>, limit| since.is_some_and(|d| d < limit);
    if visible && within(since_shown, DOUBLE_CLICK) {
        TrayClick::Refocus
    } else if visible {
        TrayClick::Hide
    } else if within(since_blur_hid, BLUR_DEBOUNCE) {
        TrayClick::Nothing
    } else {
        TrayClick::Show
    }
}

/// How the main window behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    /// Over the tray icon, on top, out of the taskbar; hides on blur and Esc.
    Panel,
    /// A normal (still frameless) window with a taskbar button, which stays
    /// when it loses focus.
    Window,
}

/// A panel only once set up and with a tray icon to open it from. During
/// first run onboarding sends the user to other apps and back, and they
/// don't know the tray yet; without a tray icon nothing could reopen it.
pub fn window_mode(set_up: bool, tray: bool) -> WindowMode {
    if set_up && tray {
        WindowMode::Panel
    } else {
        WindowMode::Window
    }
}

/// What losing focus does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blur {
    Stay,
    /// Look again after this long, and hide unless focus came back.
    CheckAfter(Duration),
}

/// Losing focus `since_shown` after the window opened. A panel looks again
/// once focus has settled, and a blur right after it opened (a double
/// click's second press) once the double click is over, so it's never lost.
pub fn blur(mode: WindowMode, since_shown: Option<Duration>) -> Blur {
    if mode == WindowMode::Window {
        return Blur::Stay;
    }
    let rest = since_shown.map_or(Duration::ZERO, |d| DOUBLE_CLICK.saturating_sub(d));
    Blur::CheckAfter(rest.max(BLUR_SETTLE))
}

/// The window when a blur's wait is over.
#[derive(Clone, Copy, Debug)]
pub struct BlurCheck {
    pub visible: bool,
    pub focused: bool,
    /// A window of ours (a file picker, say) is in front.
    pub ours_in_front: bool,
}

/// Whether a blur's check hides the panel once its wait is over: only if the
/// panel is still the show the blur came from (`shown_then`, the show time
/// when it arrived, is still `shown_now`), and still visible, not focused,
/// with no window of ours in front. A check from an earlier show (the panel
/// was hidden and shown again during the wait) leaves the new show alone.
pub fn blur_hides(shown_then: Option<Instant>, shown_now: Option<Instant>, w: BlurCheck) -> bool {
    shown_then == shown_now && w.visible && !w.focused && !w.ours_in_front
}

/// Whether Esc hides the window: only a panel, and not while Esc is
/// cancelling a dictation or a read (`busy`).
pub fn esc_hides(mode: WindowMode, busy: bool) -> bool {
    mode == WindowMode::Panel && !busy
}

/// What the window's close button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dismiss {
    Hide,
    Minimize,
}

/// Hide to the tray; with no tray icon, minimize, so the taskbar brings it
/// back.
pub fn dismiss(tray: bool) -> Dismiss {
    if tray {
        Dismiss::Hide
    } else {
        Dismiss::Minimize
    }
}

/// Whether the tray icon shows. On Windows always, whatever an old store
/// says: the panel opens from it.
pub fn shows_tray_icon(windows: bool, stored: bool) -> bool {
    windows || stored
}

/// Whether the panel opens by itself when the app starts: at first run, when
/// it holds the onboarding, and when no speech model is on disk, so the person
/// sees why dictation can't work and the Download button. That happens after
/// uninstalling, which always deletes the downloads, then installing again.
/// Otherwise it waits for a click.
pub fn opens_at_start(set_up: bool, has_speech_model: bool) -> bool {
    !set_up || !has_speech_model
}

/// When the panel last opened and when losing focus last hid it, and the
/// rect of the tray click that is opening it.
struct Timing {
    shown: Option<Instant>,
    blur_hid: Option<Instant>,
    clicked: Option<Rect>,
}

static TIMING: Mutex<Timing> = Mutex::new(Timing {
    shown: None,
    blur_hid: None,
    clicked: None,
});

fn timing() -> std::sync::MutexGuard<'static, Timing> {
    TIMING.lock().unwrap_or_else(|e| e.into_inner())
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

/// Whether there is a tray icon to open the window from.
fn tray_available(app: &AppHandle) -> bool {
    let no_tray = app
        .try_state::<crate::cli::CliArgs>()
        .is_some_and(|args| args.no_tray);
    !no_tray && crate::settings::get_settings(app).show_tray_icon
}

fn mode(app: &AppHandle) -> WindowMode {
    let set_up = crate::settings::get_settings(app).onboarding_completed;
    window_mode(set_up, tray_available(app))
}

/// Makes the main window a panel or a normal window, as [`window_mode`]
/// says: at start, and when onboarding completes.
pub fn apply_mode(app: &AppHandle) {
    let Some(window) = main_window(app) else {
        return;
    };
    let panel = mode(app) == WindowMode::Panel;
    let _ = window.set_always_on_top(panel);
    let _ = window.set_skip_taskbar(panel);
}

/// The tray icon's rect in physical pixels, if the tray can tell.
fn tray_rect(app: &AppHandle) -> Option<Rect> {
    let rect = app.tray_by_id("handy")?.rect().ok()??;
    to_rect(&rect, app)
}

fn to_rect(rect: &tauri::Rect, app: &AppHandle) -> Option<Rect> {
    // Windows reports physical pixels; a logical rect is scaled by the
    // primary monitor's factor, the best guess there is.
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map_or(1.0, |m| m.scale_factor());
    let position = rect.position.to_physical::<f64>(scale);
    let size = rect.size.to_physical::<f64>(scale);
    Some(Rect::new(
        position.x.round() as i32,
        position.y.round() as i32,
        size.width.round() as i32,
        size.height.round() as i32,
    ))
}

/// The work area and scale factor of the monitor at `point`, or of the
/// primary monitor with no point.
fn monitor_at(app: &AppHandle, point: Option<(i32, i32)>) -> Option<(Rect, f64)> {
    let monitor = match point {
        Some((x, y)) => app.monitor_from_point(x as f64, y as f64).ok().flatten(),
        None => None,
    }
    .or_else(|| app.primary_monitor().ok().flatten())?;
    let scale = monitor.scale_factor();
    #[cfg(windows)]
    if let Some(work) = windows_work_area(point) {
        return Some((work, scale));
    }
    let work = monitor.work_area();
    Some((
        Rect::new(
            work.position.x,
            work.position.y,
            work.size.width as i32,
            work.size.height as i32,
        ),
        scale,
    ))
}

/// The work area (`rcWork`) of the monitor at `point`, or of the primary
/// monitor with no point, from Windows itself.
#[cfg(windows)]
fn windows_work_area(point: Option<(i32, i32)>) -> Option<Rect> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTOPRIMARY,
    };
    let (pt, flags) = match point {
        Some((x, y)) => (POINT { x, y }, MONITOR_DEFAULTTONEAREST),
        None => (POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain Win32 queries; `info` is sized for GetMonitorInfoW.
    let ok = unsafe {
        let monitor = MonitorFromPoint(pt, flags);
        GetMonitorInfoW(monitor, &mut info).as_bool()
    };
    if !ok {
        return None;
    }
    let r = info.rcWork;
    Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// Moves the panel above the tray icon, sized for that icon's monitor:
/// the icon a click just reported, else the icon's rect as the tray tells
/// it, else the bottom right of the primary screen. Called around every
/// show (`show_main_window`), so every way in opens it in its place.
pub fn place(app: &AppHandle, window: &WebviewWindow) {
    let clicked = timing().clicked;
    let tray = clicked.or_else(|| tray_rect(app));
    let Some((work, scale)) = monitor_at(app, tray.map(|t| t.center())) else {
        return;
    };
    let size = Size {
        width: (PANEL_SIZE.0 * scale).round() as i32,
        height: (PANEL_SIZE.1 * scale).round() as i32,
    };
    let (x, y) = match tray {
        Some(tray) => panel_position(tray, size, work),
        None => corner_position(size, work),
    };
    let _ = window.set_size(tauri::LogicalSize::new(PANEL_SIZE.0, PANEL_SIZE.1));
    if let Err(e) = window.set_position(tauri::PhysicalPosition::new(x, y)) {
        log::warn!("Failed to place the panel: {e}");
    }
}

/// The panel was just shown: placed again (a move to a monitor with
/// another scale resizes it), and timed for [`tray_click`].
pub fn shown(app: &AppHandle, window: &WebviewWindow) {
    place(app, window);
    let mut t = timing();
    t.shown = Some(Instant::now());
    t.clicked = None;
}

/// Hides the panel. Its text box's selection goes with it.
pub fn hide(app: &AppHandle) {
    if let Some(window) = main_window(app) {
        let _ = window.hide();
    }
    crate::selection::clear_own_selection();
}

/// A left click on the tray icon at `rect`: toggles the panel; `show`
/// opens it the way every other caller does.
pub fn on_tray_click(app: &AppHandle, rect: &tauri::Rect, show: fn(&AppHandle)) {
    let Some(window) = main_window(app) else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false);
    let (since_shown, since_blur_hid) = {
        let t = timing();
        (
            t.shown.map(|i| i.elapsed()),
            t.blur_hid.map(|i| i.elapsed()),
        )
    };
    match tray_click(visible, since_shown, since_blur_hid) {
        TrayClick::Show => {
            timing().clicked = to_rect(rect, app);
            show(app);
        }
        TrayClick::Hide => hide(app),
        TrayClick::Refocus => {
            let _ = window.set_focus();
        }
        TrayClick::Nothing => {}
    }
}

/// The panel lost focus: once focus has settled, hide it unless it came
/// back or went to another window of ours (a file dialog it opened).
pub fn on_blur(app: &AppHandle) {
    let shown_then = timing().shown;
    let since_shown = shown_then.map(|i| i.elapsed());
    let Blur::CheckAfter(wait) = blur(mode(app), since_shown) else {
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Some(window) = main_window(&handle) else {
                return;
            };
            let now = BlurCheck {
                visible: window.is_visible().unwrap_or(false),
                focused: window.is_focused().unwrap_or(false),
                ours_in_front: foreground_is_ours(),
            };
            let shown_now = timing().shown;
            if blur_hides(shown_then, shown_now, now) {
                timing().blur_hid = Some(Instant::now());
                hide(&handle);
            }
        });
    });
}

/// Whether the window in front belongs to this process.
#[cfg(windows)]
fn foreground_is_ours() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    // SAFETY: plain Win32 queries.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid == std::process::id()
}

#[cfg(not(windows))]
fn foreground_is_ours() -> bool {
    false
}

/// Esc in the panel. It hides the panel, unless Esc is cancelling a
/// dictation or a read, or the window isn't a panel.
#[tauri::command]
#[specta::specta]
pub fn hide_panel(app: AppHandle) {
    let recording = app
        .try_state::<std::sync::Arc<crate::managers::audio::AudioRecordingManager>>()
        .is_some_and(|audio| audio.is_recording());
    let busy = recording || crate::tts::read_aloud::is_reading(&app);
    if esc_hides(mode(&app), busy) {
        hide(&app);
    }
}

/// Whether there is a tray icon to open the window from, so onboarding's
/// close button can say where the app goes.
#[tauri::command]
#[specta::specta]
pub fn has_tray_icon(app: AppHandle) -> bool {
    tray_available(&app)
}

/// The window's own close button (it has no frame): hides it to the tray,
/// or minimizes it when there is no tray icon.
#[tauri::command]
#[specta::specta]
pub fn dismiss_window(app: AppHandle) {
    match dismiss(tray_available(&app)) {
        Dismiss::Hide => hide(&app),
        Dismiss::Minimize => {
            if let Some(window) = main_window(&app) {
                let _ = window.minimize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size {
        width: 540,
        height: 840,
    };

    /// A 1920×1080 screen at 150 % with a 72 px taskbar at the bottom.
    fn bottom_bar() -> Rect {
        Rect::new(0, 0, 1920, 1008)
    }

    #[test]
    fn above_a_bottom_taskbar_the_panel_sits_over_the_icon() {
        let icon = Rect::new(1500, 1020, 48, 48);
        let (x, y) = panel_position(icon, SIZE, bottom_bar());
        // Centred on the icon, its bottom a gap above the taskbar.
        assert_eq!(x, 1500 + 24 - 540 / 2);
        assert_eq!(y, 1008 - GAP - 840);
    }

    #[test]
    fn below_a_top_taskbar_the_panel_hangs_under_the_icon() {
        let work = Rect::new(0, 72, 1920, 1008);
        let icon = Rect::new(1500, 12, 48, 48);
        let (x, y) = panel_position(icon, SIZE, work);
        assert_eq!(x, 1500 + 24 - 540 / 2);
        assert_eq!(y, 72 + GAP);
    }

    #[test]
    fn an_icon_near_the_screen_edge_keeps_the_panel_on_screen() {
        let icon = Rect::new(1880, 1020, 40, 48);
        let (x, _) = panel_position(icon, SIZE, bottom_bar());
        assert_eq!(x, 1920 - GAP - 540);
        let icon = Rect::new(4, 1020, 40, 48);
        let (x, _) = panel_position(icon, SIZE, bottom_bar());
        assert_eq!(x, GAP);
    }

    #[test]
    fn beside_a_side_taskbar_the_panel_sits_level_with_the_icon() {
        let work = Rect::new(0, 0, 1848, 1080);
        let icon = Rect::new(1860, 1000, 48, 48);
        let (x, y) = panel_position(icon, SIZE, work);
        assert_eq!(x, 1848 - GAP - 540);
        assert_eq!(y, 1080 - GAP - 840);
    }

    #[test]
    fn on_a_second_monitor_the_panel_stays_on_that_monitor() {
        // A monitor left of the primary one, its taskbar at the bottom.
        let work = Rect::new(-2560, 0, 2560, 1392);
        let icon = Rect::new(-60, 1400, 40, 40);
        let (x, y) = panel_position(icon, SIZE, work);
        assert_eq!(x, -GAP - 540);
        assert_eq!(y, 1392 - GAP - 840);
    }

    #[test]
    fn an_icon_inside_the_work_area_opens_the_panel_above_it() {
        // An auto-hiding taskbar leaves the work area whole.
        let work = Rect::new(0, 0, 1920, 1080);
        let icon = Rect::new(1500, 1030, 48, 48);
        let (_, y) = panel_position(icon, SIZE, work);
        assert_eq!(y, 1030 - GAP - 840);
        // With no room above, below it.
        let icon = Rect::new(1500, 4, 48, 48);
        let (_, y) = panel_position(icon, SIZE, work);
        assert_eq!(y, 4 + 48 + GAP);
    }

    #[test]
    fn with_no_icon_the_panel_opens_at_the_bottom_right() {
        assert_eq!(
            corner_position(SIZE, bottom_bar()),
            (1920 - GAP - 540, 1008 - GAP - 840)
        );
    }

    #[test]
    fn a_panel_taller_than_the_work_area_keeps_its_top_on_screen() {
        let work = Rect::new(0, 0, 800, 600);
        let icon = Rect::new(700, 610, 40, 40);
        assert_eq!(panel_position(icon, SIZE, work), (800 - GAP - 540, 0));
    }

    fn ms(ms: u64) -> Option<Duration> {
        Some(Duration::from_millis(ms))
    }

    #[test]
    fn a_click_on_the_icon_toggles_the_panel() {
        assert_eq!(tray_click(false, None, None), TrayClick::Show);
        assert_eq!(tray_click(true, ms(5_000), None), TrayClick::Hide);
    }

    #[test]
    fn a_click_that_took_focus_from_the_panel_closes_it_for_good() {
        // Pressing on the icon blurred the panel, which hid; the click that
        // follows must not open it again.
        assert_eq!(tray_click(false, ms(5_000), ms(80)), TrayClick::Nothing);
        assert_eq!(tray_click(false, ms(5_000), ms(390)), TrayClick::Nothing);
        // A click well after a blur hid it opens it.
        assert_eq!(tray_click(false, ms(5_000), ms(2_000)), TrayClick::Show);
        // Hidden some other way (Esc, the icon): the next click opens it.
        assert_eq!(tray_click(false, ms(5_000), None), TrayClick::Show);
    }

    #[test]
    fn a_double_click_leaves_the_panel_open() {
        // The second click of a double click lands right after the first
        // opened it: keep it open, and take focus back from the taskbar.
        assert_eq!(tray_click(true, ms(200), None), TrayClick::Refocus);
    }

    #[test]
    fn the_panel_opens_by_itself_at_first_run_or_without_a_speech_model() {
        assert!(opens_at_start(false, false));
        assert!(opens_at_start(false, true));
        assert!(opens_at_start(true, false));
        assert!(!opens_at_start(true, true));
    }

    #[test]
    fn the_window_is_a_panel_only_once_set_up_with_a_tray_icon() {
        assert_eq!(window_mode(true, true), WindowMode::Panel);
        // First run: a normal window the user can find in the taskbar.
        assert_eq!(window_mode(false, true), WindowMode::Window);
        // No tray icon to open it from: never a panel.
        assert_eq!(window_mode(true, false), WindowMode::Window);
        assert_eq!(window_mode(false, false), WindowMode::Window);
    }

    #[test]
    fn a_panel_hides_once_focus_has_settled() {
        assert_eq!(
            blur(WindowMode::Panel, ms(5_000)),
            Blur::CheckAfter(BLUR_SETTLE)
        );
    }

    #[test]
    fn a_blur_right_after_opening_is_checked_when_a_double_click_is_over() {
        // The second press of a double click blurs it 200 ms after it
        // opened: look again at 500 ms instead of dropping the blur.
        assert_eq!(
            blur(WindowMode::Panel, ms(200)),
            Blur::CheckAfter(Duration::from_millis(300))
        );
        // Never sooner than focus takes to settle.
        assert_eq!(
            blur(WindowMode::Panel, ms(480)),
            Blur::CheckAfter(BLUR_SETTLE)
        );
    }

    #[test]
    fn a_normal_window_stays_when_it_loses_focus() {
        assert_eq!(blur(WindowMode::Window, ms(5_000)), Blur::Stay);
        assert_eq!(blur(WindowMode::Window, ms(100)), Blur::Stay);
    }

    #[test]
    fn a_blur_check_hides_only_the_show_it_was_for() {
        let then = Instant::now();
        let later = then + Duration::from_millis(300);
        let away = BlurCheck {
            visible: true,
            focused: false,
            ours_in_front: false,
        };
        assert!(blur_hides(Some(then), Some(then), away));
        // Shown again while the check waited: that show is left alone.
        assert!(!blur_hides(Some(then), Some(later), away));
        // Hidden, refocused, or one of our own dialogs in front: it stays.
        for stays in [
            BlurCheck {
                visible: false,
                ..away
            },
            BlurCheck {
                focused: true,
                ..away
            },
            BlurCheck {
                ours_in_front: true,
                ..away
            },
        ] {
            assert!(!blur_hides(Some(then), Some(then), stays));
        }
    }

    #[test]
    fn esc_hides_only_an_idle_panel() {
        assert!(esc_hides(WindowMode::Panel, false));
        // Esc cancels a dictation or a read; the panel stays.
        assert!(!esc_hides(WindowMode::Panel, true));
        // A normal window isn't hidden by Esc: with no tray, nothing would
        // bring it back.
        assert!(!esc_hides(WindowMode::Window, false));
    }

    #[test]
    fn closing_hides_to_the_tray_or_minimizes_without_one() {
        assert_eq!(dismiss(true), Dismiss::Hide);
        assert_eq!(dismiss(false), Dismiss::Minimize);
    }

    #[test]
    fn windows_always_shows_the_tray_icon() {
        // The panel opens from it, so a stored "off" is ignored on Windows.
        assert!(shows_tray_icon(true, false));
        assert!(shows_tray_icon(true, true));
        assert!(!shows_tray_icon(false, false));
        assert!(shows_tray_icon(false, true));
    }
}

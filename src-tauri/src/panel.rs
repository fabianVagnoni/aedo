//! Local Voice: the main window is a small panel above the tray icon, as in
//! Mullvad (spec §5.7). A left click on the icon toggles it; it hides when
//! it loses focus and on Esc.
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

/// A click on the icon this soon after the panel lost focus is the click
/// that took it: the panel has already hidden for it.
const BLUR_DEBOUNCE: Duration = Duration::from_millis(250);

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
/// panel last opened and `since_blur` after it last lost focus.
pub fn tray_click(
    visible: bool,
    since_shown: Option<Duration>,
    since_blur: Option<Duration>,
) -> TrayClick {
    let within = |since: Option<Duration>, limit| since.is_some_and(|d| d < limit);
    if visible && within(since_shown, DOUBLE_CLICK) {
        TrayClick::Refocus
    } else if visible {
        TrayClick::Hide
    } else if within(since_blur, BLUR_DEBOUNCE) {
        TrayClick::Nothing
    } else {
        TrayClick::Show
    }
}

/// Whether the panel hides when it loses focus, `since_shown` after it
/// opened. Not during first run, while the user doesn't know where it
/// lives yet, and not right after it opened (a double click's second press).
pub fn hides_on_blur(set_up: bool, since_shown: Option<Duration>) -> bool {
    set_up && !since_shown.is_some_and(|d| d < DOUBLE_CLICK)
}

/// Whether the panel opens by itself when the app starts: only at first
/// run, when it holds the onboarding. Otherwise it waits for a click.
pub fn opens_at_start(set_up: bool) -> bool {
    !set_up
}

/// When the panel last opened and last lost focus, and the rect of the
/// tray click that is opening it.
struct Timing {
    shown: Option<Instant>,
    blurred: Option<Instant>,
    clicked: Option<Rect>,
}

static TIMING: Mutex<Timing> = Mutex::new(Timing {
    shown: None,
    blurred: None,
    clicked: None,
});

fn timing() -> std::sync::MutexGuard<'static, Timing> {
    TIMING.lock().unwrap_or_else(|e| e.into_inner())
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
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
    let (since_shown, since_blur) = {
        let t = timing();
        (t.shown.map(|i| i.elapsed()), t.blurred.map(|i| i.elapsed()))
    };
    match tray_click(visible, since_shown, since_blur) {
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
    let since_shown = {
        let mut t = timing();
        t.blurred = Some(Instant::now());
        t.shown.map(|i| i.elapsed())
    };
    let set_up = crate::settings::get_settings(app).onboarding_completed;
    if !hides_on_blur(set_up, since_shown) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(BLUR_SETTLE);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Some(window) = main_window(&handle) else {
                return;
            };
            let visible = window.is_visible().unwrap_or(false);
            let focused = window.is_focused().unwrap_or(false);
            if visible && !focused && !foreground_is_ours() {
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

/// Esc in the panel.
#[tauri::command]
#[specta::specta]
pub fn hide_panel(app: AppHandle) {
    hide(&app);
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
        // A click well after a blur opens it.
        assert_eq!(tray_click(false, ms(5_000), ms(2_000)), TrayClick::Show);
    }

    #[test]
    fn a_double_click_leaves_the_panel_open() {
        // The second click of a double click lands right after the first
        // opened it: keep it open, and take focus back from the taskbar.
        assert_eq!(tray_click(true, ms(200), ms(150)), TrayClick::Refocus);
    }

    #[test]
    fn the_panel_opens_by_itself_only_at_first_run() {
        assert!(opens_at_start(false));
        assert!(!opens_at_start(true));
    }

    #[test]
    fn the_panel_hides_on_blur_once_set_up() {
        assert!(hides_on_blur(true, ms(5_000)));
        // The second press of a double click blurs it right after it opened.
        assert!(!hides_on_blur(true, ms(200)));
        // During first run it stays put: the user doesn't know the tray yet.
        assert!(!hides_on_blur(false, ms(5_000)));
    }
}

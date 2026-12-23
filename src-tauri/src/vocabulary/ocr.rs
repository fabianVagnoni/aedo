//! OCR of the dictated window, when UI Automation gave few screen words (issue #5).
//!
//! Some apps expose little text to UI Automation (Cursor gave 4 terms in the S2 measurements;
//! canvas-drawn apps give none). [`start_ocr`] reads the window's own pixels (`PrintWindow` with
//! full content, so nothing covering it, Aedo's overlay included, is read) and runs Windows' own
//! OCR (`Windows.Media.Ocr`, local, part of Windows) on them, on a thread of its own below normal
//! priority. One runs at a time; one still running after 5 s is abandoned. The caller picks
//! screen words from the text with capture's rules (`active.rs`). Design:
//! docs/superpowers/specs/2026-12-23-ocr-fallback-design.md.
//!
//! Pixels and text live only during the OCR. Logs carry sizes, counts and times, never text.

/// What the OCR read, or `None`; called on the OCR's thread, or right away when another OCR is
/// still running. Dropped uncalled if the thread can't be started.
pub type OcrDone = Box<dyn FnOnce(Option<String>) + Send>;

/// Starts OCR of the window `hwnd`. Never waits.
#[cfg(windows)]
pub(crate) fn start_ocr(hwnd: isize, on_done: OcrDone) {
    windows_ocr::start(hwnd, on_done);
}

/// Off Windows there is no OCR.
#[cfg(not(windows))]
pub(crate) fn start_ocr(_hwnd: isize, on_done: OcrDone) {
    on_done(None);
}

#[cfg(windows)]
mod windows_ocr {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::Mutex;
    use std::thread;
    use std::time::{Duration, Instant};

    use log::{info, warn};
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    use super::OcrDone;

    /// `PW_RENDERFULLCONTENT`: the window as DWM composes it, so GPU-drawn apps (Chromium,
    /// Electron) come out too. Not in the Win32 metadata.
    const PW_RENDERFULLCONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    /// Most pixels an image given to OCR may have, enlarged or not: a full-HD window doubled
    /// (8.3 million) or a 4K one as it is fits, at about 40 MB for each copy of the image that
    /// exists at once. A larger window is not read.
    const MAX_OCR_PIXELS: u64 = 10_000_000;
    /// An OCR still running this long after it started is abandoned.
    const ABANDON_AFTER: Duration = Duration::from_secs(5);

    /// The last OCR's number, and the running one's number and start.
    static RUNNING: Mutex<(u64, Option<(u64, Instant)>)> = Mutex::new((0, None));

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn start(hwnd: isize, on_done: OcrDone) {
        let now = Instant::now();
        let id = {
            let mut state = lock(&RUNNING);
            let (last, running) = &mut *state;
            if let Some((_, since)) = *running {
                if now.saturating_duration_since(since) < ABANDON_AFTER {
                    drop(state);
                    info!("[vocabulary] OCR skipped: the previous one is still running");
                    on_done(None);
                    return;
                }
                warn!("[vocabulary] OCR stuck for 5 s; starting a new one");
            }
            *last += 1;
            *running = Some((*last, now));
            *last
        };
        let spawned = thread::Builder::new()
            .name("vocabulary-ocr".into())
            .spawn(move || run(id, hwnd, on_done));
        if let Err(e) = spawned {
            finish(id);
            warn!("[vocabulary] the OCR thread did not start: {e}");
        }
    }

    /// The OCR `id` ended: the next may start.
    fn finish(id: u64) {
        let mut state = lock(&RUNNING);
        if state.1.is_some_and(|(running, _)| running == id) {
            state.1 = None;
        }
    }

    fn run(id: u64, hwnd: isize, on_done: OcrDone) {
        let started = Instant::now();
        // SAFETY: lowers this thread's own priority.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        // SAFETY: COM is initialized once on this thread, which owns no windows, and
        // uninitialized below after every COM and WinRT object is dropped.
        let text = if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_ok()
        {
            let read = catch_unwind(AssertUnwindSafe(|| read(HWND(hwnd as *mut _))));
            // SAFETY: balances CoInitializeEx above; `read` dropped everything it made.
            unsafe { CoUninitialize() };
            match read {
                Ok(Ok(read)) => {
                    info!(
                        "[vocabulary] OCR of a {}x{} window at {}x: {} lines, {} characters in {} \
                         ms (pixels {} ms)",
                        read.width / read.scale,
                        read.height / read.scale,
                        read.scale,
                        read.lines,
                        read.text.chars().count(),
                        started.elapsed().as_millis(),
                        read.pixels_ms
                    );
                    Some(read.text)
                }
                Ok(Err(reason)) => {
                    info!("[vocabulary] no OCR: {reason}");
                    None
                }
                Err(_) => {
                    warn!("[vocabulary] OCR panicked");
                    None
                }
            }
        } else {
            warn!("[vocabulary] COM initialization failed; no OCR");
            None
        };
        finish(id);
        if catch_unwind(AssertUnwindSafe(|| on_done(text))).is_err() {
            warn!("[vocabulary] handling the OCR panicked");
        }
    }

    pub(super) struct Read {
        pub(super) text: String,
        pub(super) lines: usize,
        pub(super) width: u32,
        pub(super) height: u32,
        /// How many times the pixels were enlarged.
        pub(super) scale: u32,
        pub(super) pixels_ms: u128,
    }

    /// The window's text by OCR, or a fixed reason it has none. COM must be initialized.
    pub(super) fn read(hwnd: HWND) -> Result<Read, &'static str> {
        read_at(hwnd, None)
    }

    /// [`read`], enlarged `scale` times, or as [`scale_for`] decides.
    pub(super) fn read_at(hwnd: HWND, scale: Option<u32>) -> Result<Read, &'static str> {
        let started = Instant::now();
        let max = OcrEngine::MaxImageDimension().unwrap_or(0);
        let (pixels, width, height, scale) = pixels(hwnd, scale, max)?;
        let pixels_ms = started.elapsed().as_millis();
        let engine =
            OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "no OCR language")?;
        let buffer =
            CryptographicBuffer::CreateFromByteArray(&pixels).map_err(|_| "no pixel buffer")?;
        drop(pixels);
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            width as i32,
            height as i32,
            BitmapAlphaMode::Ignore,
        )
        .map_err(|_| "no bitmap")?;
        drop(buffer);
        let result = engine
            .RecognizeAsync(&bitmap)
            .and_then(|operation| operation.get())
            .map_err(|_| "OCR failed")?;
        let lines = result.Lines().map_err(|_| "OCR failed")?;
        let mut text = String::new();
        let mut count = 0;
        for line in lines {
            if let Ok(line) = line.Text() {
                text.push_str(&line.to_string_lossy());
                text.push('\n');
                count += 1;
            }
        }
        Ok(Read {
            text,
            lines: count,
            width,
            height,
            scale,
            pixels_ms,
        })
    }

    /// How much to enlarge a window's pixels before OCR. Windows' OCR misreads text under
    /// about 15 px ("Okonküo" for Okonkwo at 11 px; right at twice the size), so below 150%
    /// display scaling the image is doubled, if the doubled image [`fits`].
    fn scale_for(hwnd: HWND, width: u32, height: u32, max_side: u32) -> u32 {
        // SAFETY: a plain query of any window handle; 0 when it fails.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi < 144 && fits(width * 2, height * 2, max_side) {
            2
        } else {
            1
        }
    }

    /// Whether OCR takes an image this size: at most `max_side` (`MaxImageDimension`) on each
    /// side and [`MAX_OCR_PIXELS`] in all.
    pub(super) fn fits(width: u32, height: u32, max_side: u32) -> bool {
        (1..=max_side).contains(&width)
            && (1..=max_side).contains(&height)
            && u64::from(width) * u64::from(height) <= MAX_OCR_PIXELS
    }

    /// The screen's device context, released when dropped.
    struct Screen(HDC);

    impl Drop for Screen {
        fn drop(&mut self) {
            // SAFETY: got by `GetDC(None)` in `pixels`, released once.
            unsafe {
                ReleaseDC(None, self.0);
            }
        }
    }

    /// A memory device context holding a bitmap of its own, released when dropped.
    struct Canvas {
        memory: HDC,
        bitmap: HBITMAP,
        /// The bitmap `memory` held before ours was selected into it.
        previous: HGDIOBJ,
    }

    impl Canvas {
        fn new(screen: HDC, width: i32, height: i32) -> Option<Canvas> {
            // SAFETY: each object made is owned by the value returned, or released here when a
            // later step fails.
            unsafe {
                let memory = CreateCompatibleDC(Some(screen));
                if memory.is_invalid() {
                    return None;
                }
                let bitmap = CreateCompatibleBitmap(screen, width, height);
                if bitmap.is_invalid() {
                    let _ = DeleteDC(memory);
                    return None;
                }
                let previous = SelectObject(memory, bitmap.into());
                Some(Canvas {
                    memory,
                    bitmap,
                    previous,
                })
            }
        }

        /// The bitmap as BGRA bytes, rows top-down.
        fn bytes(&self, width: i32, height: i32) -> Option<Vec<u8>> {
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Negative: rows run top-down.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bytes = vec![0u8; width as usize * height as usize * 4];
            // GetDIBits needs the bitmap out of every device context.
            // SAFETY: `bytes` holds `height` rows of `width` 32-bit pixels, as `info` describes.
            let rows = unsafe {
                SelectObject(self.memory, self.previous);
                let rows = GetDIBits(
                    self.memory,
                    self.bitmap,
                    0,
                    height as u32,
                    Some(bytes.as_mut_ptr().cast::<c_void>()),
                    &mut info,
                    DIB_RGB_COLORS,
                );
                SelectObject(self.memory, self.bitmap.into());
                rows
            };
            (rows == height).then_some(bytes)
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: made in `new`, released once, the bitmap after it is deselected.
            unsafe {
                SelectObject(self.memory, self.previous);
                let _ = DeleteObject(self.bitmap.into());
                let _ = DeleteDC(self.memory);
            }
        }
    }

    /// The window as `(BGRA bytes, width, height, scale)`, rows top-down, enlarged `scale`
    /// times (or as [`scale_for`] decides) by GDI's halftone stretch. `PrintWindow` copies the
    /// window alone, not what covers it.
    fn pixels(
        hwnd: HWND,
        scale: Option<u32>,
        max_side: u32,
    ) -> Result<(Vec<u8>, u32, u32, u32), &'static str> {
        const NO_PIXELS: &str = "no pixels";
        let mut rect = RECT::default();
        // SAFETY: a plain query of any window handle.
        unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|_| NO_PIXELS)?;
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        if w < 1 || h < 1 {
            return Err(NO_PIXELS);
        }
        let scale = scale.unwrap_or_else(|| scale_for(hwnd, w as u32, h as u32, max_side));
        if !fits(w as u32 * scale, h as u32 * scale, max_side) {
            return Err("window larger than OCR takes");
        }
        // SAFETY: GetDC(None) is the screen's, released by `Screen`.
        let screen = Screen(unsafe { GetDC(None) });
        if screen.0.is_invalid() {
            return Err(NO_PIXELS);
        }
        let window = Canvas::new(screen.0, w, h).ok_or(NO_PIXELS)?;
        // SAFETY: the canvas holds a bitmap the window's size.
        if !unsafe { PrintWindow(hwnd, window.memory, PW_RENDERFULLCONTENT) }.as_bool() {
            return Err("window not printed");
        }
        if scale <= 1 {
            let bytes = window.bytes(w, h).ok_or(NO_PIXELS)?;
            return Ok((bytes, w as u32, h as u32, 1));
        }
        let (sw, sh) = (w * scale as i32, h * scale as i32);
        let large = Canvas::new(screen.0, sw, sh).ok_or(NO_PIXELS)?;
        // SAFETY: both canvases are live; HALFTONE averages, so small text keeps its shapes.
        let stretched = unsafe {
            SetStretchBltMode(large.memory, HALFTONE);
            let _ = SetBrushOrgEx(large.memory, 0, 0, None);
            StretchBlt(
                large.memory,
                0,
                0,
                sw,
                sh,
                Some(window.memory),
                0,
                0,
                w,
                h,
                SRCCOPY,
            )
        };
        drop(window);
        if !stretched.as_bool() {
            return Err(NO_PIXELS);
        }
        let bytes = large.bytes(sw, sh).ok_or(NO_PIXELS)?;
        Ok((bytes, sw as u32, sh as u32, scale))
    }
}

#[cfg(all(test, windows))]
mod tests;

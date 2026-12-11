//! A video's length, whether it has a sound track, and three frames as PNG, for the description
//! of a video (spec 2026-12-08-stickers-videos-design.md, section 5.4 "Frames", file part).
//!
//! Rules this file enforces:
//!
//! - Frames are taken at 5 %, 50 % and 95 % of the length ([`frame_times`]), each the first
//!   sample at or after that time (a seek lands on the key frame before it, so the samples in
//!   between are decoded and dropped), as RGB32 through Media Foundation's source
//!   reader with video processing on (so any codec the machine can decode, in any pixel format,
//!   arrives as BGRA).
//! - A frame is read with the stride the output type reports and cut to its display aperture
//!   when it has one (a 1080p H.264 frame decodes as 1088 rows); a negative stride means the
//!   rows are bottom-up ([`crop_to_bgra`]).
//! - A frame is scaled down to at most 512 px on its long side, never up, alpha dropped, and
//!   encoded as PNG ([`to_png`]).
//! - A video's frame is turned as its player would show it: a phone stores what the sensor saw
//!   and flags how far that is turned (`MF_MT_VIDEO_ROTATION` on the native type, the stored
//!   frame's counter-clockwise turn), which Media Foundation's reader does not undo; the frame is
//!   turned back clockwise ([`Turn`]). Checked against ffmpeg's picture of the same file.
//! - Media Foundation runs on the calling thread, which this file starts it on and shuts it
//!   down on, around each call (COM multithreaded): the caller is the feed thread, which owns
//!   no COM object of its own while it waits.
//! - Any failure gives `None` or fewer frames, logged as a fixed reason: never a path, a file
//!   name or the text of an HRESULT (a file name can hold a contact's name).
//!
//! Screen frames of a WhatsApp sound sticker (section 5.4, screen part), taken while it plays:
//!
//! - A screen frame is kept only while the sticker is in plain view ([`keep`]): its window is
//!   the foreground window, the pointer's window is that same window, the sticker's area is
//!   where it was when the listen began, and our own card does not overlap it. Rectangles use
//!   Win32's convention, right and bottom exclusive: a card that shares even one column or row
//!   with the area overlaps it, a card that only touches its edge does not.
//! - The screen is copied with GDI ([`grab`]) in physical pixels as BGRA, top-down, and every
//!   GDI object is released on every path. The pixels belong to the owner's screen: they are
//!   never logged or written, and the functions here log nothing about where anything is.
//! - At most three of the kept frames are described: the first, the middle one and the last
//!   ([`pick_three`]).
//!
//! Off Windows, [`video_info`] gives `None`, [`video_frames`] none, [`grab`] `None` and
//! [`look`] a look that is never kept.

use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use image::imageops::FilterType;
use image::{ImageFormat, RgbImage};

use crate::vocabulary::capture::Rect;

/// One frame, encoded as PNG.
pub(crate) type Png = Vec<u8>;

/// The longest side of a frame handed on, in pixels.
const FRAME_LONG_SIDE: u32 = 512;

/// What a video file holds, as far as the description needs to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VideoInfo {
    pub duration: Duration,
    pub has_audio: bool,
}

/// Where the three frames are taken: 5 %, 50 % and 95 % of the length.
pub(crate) fn frame_times(duration: Duration) -> [Duration; 3] {
    [5, 50, 95].map(|percent| {
        let nanos = duration.as_nanos() * percent / 100;
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    })
}

/// The size a frame of `width` x `height` is scaled to so its long side is at most `long_side`:
/// the aspect is kept, nothing is enlarged, and each side is at least 1.
pub(crate) fn fit(width: u32, height: u32, long_side: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= long_side {
        return (width.max(1), height.max(1));
    }
    let scale = |side: u32| {
        let scaled =
            (u64::from(side) * u64::from(long_side) + u64::from(longest) / 2) / u64::from(longest);
        u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
    };
    (scale(width), scale(height))
}

/// How far a video's stored frames are turned clockwise to show them upright, as a player (and
/// ffmpeg) shows them: its `MF_MT_VIDEO_ROTATION`, which says how far the stored frame sits
/// counter-clockwise of upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    None,
    Cw90,
    Cw180,
    Cw270,
}

impl Turn {
    /// The turn for a rotation in degrees; anything but 90, 180 or 270 is none.
    pub(crate) fn from_degrees(degrees: u32) -> Turn {
        match degrees {
            90 => Turn::Cw90,
            180 => Turn::Cw180,
            270 => Turn::Cw270,
            _ => Turn::None,
        }
    }
}

/// A frame of `width` x `height` BGRA pixels (rows packed, top-down) as a PNG whose long side is
/// at most 512 px. The alpha byte is dropped: RGB32 leaves it undefined.
pub(crate) fn to_png(bgra: &[u8], width: u32, height: u32) -> Option<Png> {
    to_png_turned(bgra, width, height, Turn::None)
}

/// [`to_png`], with the picture turned by `turn` after it is scaled.
pub(crate) fn to_png_turned(bgra: &[u8], width: u32, height: u32, turn: Turn) -> Option<Png> {
    let pixels = (width as usize).checked_mul(height as usize)?;
    if pixels == 0 || bgra.len() < pixels.checked_mul(4)? {
        return None;
    }
    let rgb: Vec<u8> = bgra[..pixels * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, _]| [r, g, b])
        .collect();
    let mut image = RgbImage::from_raw(width, height, rgb)?;
    let (out_width, out_height) = fit(width, height, FRAME_LONG_SIDE);
    if (out_width, out_height) != (width, height) {
        image = image::imageops::resize(&image, out_width, out_height, FilterType::Triangle);
    }
    // The image crate turns clockwise too.
    image = match turn {
        Turn::None => image,
        Turn::Cw90 => image::imageops::rotate90(&image),
        Turn::Cw180 => image::imageops::rotate180(&image),
        Turn::Cw270 => image::imageops::rotate270(&image),
    };
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// The part of a decoded frame that is the picture: Media Foundation's minimum display
/// aperture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Aperture {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Reads an `MFVideoArea` blob (two `MFOffset` of a fraction word and an integer word, then the
/// area as two longs, little-endian) and keeps its whole pixels.
fn aperture_from_blob(blob: &[u8; 16]) -> Option<Aperture> {
    let int = |at: usize| i32::from(i16::from_le_bytes([blob[at], blob[at + 1]]));
    let long = |at: usize| i32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
    Some(Aperture {
        x: u32::try_from(int(2)).ok()?,
        y: u32::try_from(int(6)).ok()?,
        width: u32::try_from(long(8)).ok()?,
        height: u32::try_from(long(12)).ok()?,
    })
}

/// The picture of a decoded RGB32 buffer as packed top-down BGRA, with its size. `stride` is the
/// output type's default stride in bytes: negative when the rows are stored bottom-up, and
/// possibly wider than a row. `aperture` cuts away the padding rows and columns of a frame
/// decoded in whole macroblocks; one that does not fit the frame is ignored.
fn crop_to_bgra(
    data: &[u8],
    stride: i32,
    width: u32,
    height: u32,
    aperture: Option<Aperture>,
) -> Option<(Vec<u8>, u32, u32)> {
    let row_bytes = (width as usize).checked_mul(4)?;
    let step = stride.unsigned_abs() as usize;
    if width == 0 || height == 0 || step < row_bytes {
        return None;
    }
    let needed = step
        .checked_mul(height as usize - 1)?
        .checked_add(row_bytes)?;
    if data.len() < needed {
        return None;
    }
    let area = aperture
        .filter(|a| {
            a.width > 0
                && a.height > 0
                && a.x.checked_add(a.width).is_some_and(|end| end <= width)
                && a.y.checked_add(a.height).is_some_and(|end| end <= height)
        })
        .unwrap_or(Aperture {
            x: 0,
            y: 0,
            width,
            height,
        });
    let mut out = Vec::with_capacity(area.width as usize * area.height as usize * 4);
    for row in area.y..area.y + area.height {
        let stored = if stride < 0 { height - 1 - row } else { row };
        let start = stored as usize * step + area.x as usize * 4;
        out.extend_from_slice(&data[start..start + area.width as usize * 4]);
    }
    Some((out, area.width, area.height))
}

#[cfg(windows)]
mod mf {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use log::warn;
    use windows::core::{Result, GUID, PCWSTR};
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, IMFSample, IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
        MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32,
        MFSTARTUP_LITE, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
        MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_MT_VIDEO_ROTATION, MF_PD_DURATION,
        MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
        MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
    };
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VT_UI8;

    use super::{
        aperture_from_blob, crop_to_bgra, frame_times, to_png_turned, Png, Turn, VideoInfo,
    };

    /// Reads (samples before the wanted time, ticks and format changes included) and time the
    /// search for one frame may take. A key frame can be seconds before the wanted time: a
    /// group of pictures of 250 frames at 30 fps is 8 s.
    const MAX_READS_PER_FRAME: u32 = 1000;
    const MAX_SEARCH_PER_FRAME: Duration = Duration::from_secs(10);
    // `ReadSample`'s stream flags.
    const READER_ERROR: u32 = MF_SOURCE_READERF_ERROR.0 as u32;
    const READER_END_OF_STREAM: u32 = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;
    const READER_TYPE_CHANGED: u32 = MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32;
    /// 100 ns units in a second, Media Foundation's time base.
    const TICKS_PER_SECOND: u128 = 10_000_000;

    /// Logs a fixed reason when `result` failed, never the error: its text can name the file.
    fn step<T>(result: Result<T>, reason: &str) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(_) => {
                warn!("voice notes: frames: {reason}");
                None
            }
        }
    }

    /// Runs `work` with COM and Media Foundation started on this thread, and shuts both down
    /// after it, so every COM object `work` made is gone by then.
    fn with_media_foundation<T>(work: impl FnOnce() -> Option<T>) -> Option<T> {
        // SAFETY: COM is initialized for this thread here and uninitialized below, after
        // `work` has dropped every object it created.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_err()
        {
            warn!("voice notes: frames: COM could not start");
            return None;
        }
        // SAFETY: balanced by MFShutdown below. Lite: local files only, no sockets.
        let started = step(
            unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) },
            "Media Foundation could not start",
        );
        let result = started.and_then(|()| work());
        if result.is_some() || started.is_some() {
            // SAFETY: MFStartup succeeded on this thread above.
            let _ = unsafe { MFShutdown() };
        }
        // SAFETY: balances CoInitializeEx above.
        unsafe { CoUninitialize() };
        result
    }

    /// A source reader on `path` with video processing on, so its video comes out as RGB32.
    fn open(path: &Path) -> Option<IMFSourceReader> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: Media Foundation is started on this thread; `wide` is a NUL-terminated
        // string that outlives the call.
        unsafe {
            let mut attributes: Option<IMFAttributes> = None;
            step(MFCreateAttributes(&mut attributes, 1), "no attributes")?;
            let attributes = attributes?;
            step(
                attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1),
                "no video processing",
            )?;
            step(
                MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes),
                "could not open the video",
            )
        }
    }

    fn stream(index: windows::Win32::Media::MediaFoundation::MF_SOURCE_READER_CONSTANTS) -> u32 {
        // The constants are negative stream indexes that the API takes as their u32 bits.
        index.0 as u32
    }

    /// The length of the video in a `MF_PD_DURATION` value of 100 ns units.
    fn duration_of(reader: &IMFSourceReader) -> Option<Duration> {
        // SAFETY: the reader is alive; the variant is read as the type it declares.
        let ticks = unsafe {
            let value: PROPVARIANT = step(
                reader.GetPresentationAttribute(
                    stream(MF_SOURCE_READER_MEDIASOURCE),
                    &MF_PD_DURATION,
                ),
                "no length",
            )?;
            if value.Anonymous.Anonymous.vt != VT_UI8 {
                warn!("voice notes: frames: no length");
                return None;
            }
            value.Anonymous.Anonymous.Anonymous.uhVal
        };
        let nanos = u128::from(ticks) * 100;
        Some(Duration::new(
            u64::try_from(nanos / 1_000_000_000).ok()?,
            (nanos % 1_000_000_000) as u32,
        ))
    }

    pub(super) fn video_info(path: &Path) -> Option<VideoInfo> {
        with_media_foundation(|| {
            let reader = open(path)?;
            let duration = duration_of(&reader)?;
            // SAFETY: the reader is alive. Selecting the first audio stream fails when the
            // file has none.
            let has_audio = unsafe {
                reader
                    .SetStreamSelection(stream(MF_SOURCE_READER_FIRST_AUDIO_STREAM), true)
                    .is_ok()
            };
            Some(VideoInfo {
                duration,
                has_audio,
            })
        })
    }

    pub(super) fn video_frames(path: &Path, duration: Duration) -> Vec<Png> {
        with_media_foundation(|| {
            let reader = open(path)?;
            Some(read_frames(&reader, duration))
        })
        .unwrap_or_default()
    }

    /// How the decoder lays out its RGB32 frames: the output type's size, stride and display
    /// aperture, and the native type's turn. The decoder can announce a different one (the
    /// macroblock-padded size) with the first sample, so it is read again whenever a read says
    /// the type changed.
    #[derive(Clone, Copy)]
    struct Layout {
        stride: i32,
        width: u32,
        height: u32,
        aperture: Option<super::Aperture>,
        turn: Turn,
    }

    /// Selects the video alone and asks for RGB32.
    fn select_rgb_video(reader: &IMFSourceReader) -> Option<()> {
        let video = stream(MF_SOURCE_READER_FIRST_VIDEO_STREAM);
        // SAFETY: the reader is alive and Media Foundation is started on this thread.
        unsafe {
            step(
                reader.SetStreamSelection(stream(MF_SOURCE_READER_ALL_STREAMS), false),
                "no stream selection",
            )?;
            step(reader.SetStreamSelection(video, true), "no video stream")?;
            let wanted = step(MFCreateMediaType(), "no media type")?;
            step(
                wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video),
                "no media type",
            )?;
            step(
                wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32),
                "no media type",
            )?;
            step(
                reader.SetCurrentMediaType(video, None, &wanted),
                "the video cannot be decoded to RGB",
            )
        }
    }

    /// The layout of the video's current output type.
    fn layout_of(reader: &IMFSourceReader) -> Option<Layout> {
        // SAFETY: the reader is alive and Media Foundation is started on this thread.
        unsafe {
            let actual = step(
                reader.GetCurrentMediaType(stream(MF_SOURCE_READER_FIRST_VIDEO_STREAM)),
                "no output type",
            )?;
            let size = step(actual.GetUINT64(&MF_MT_FRAME_SIZE), "no frame size")?;
            let width = (size >> 32) as u32;
            let height = size as u32;
            // A missing stride means a plain top-down row.
            let stride = actual
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map_or(i32::try_from(u64::from(width) * 4).ok()?, |bits| {
                    bits as i32
                });
            let mut blob = [0u8; 16];
            let aperture = actual
                .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut blob, None)
                .ok()
                .and_then(|()| aperture_from_blob(&blob));
            // The file's own type carries the turn; none when it says nothing.
            let turn = reader
                .GetNativeMediaType(stream(MF_SOURCE_READER_FIRST_VIDEO_STREAM), 0)
                .and_then(|native| native.GetUINT32(&MF_MT_VIDEO_ROTATION))
                .map_or(Turn::None, Turn::from_degrees);
            Some(Layout {
                stride,
                width,
                height,
                aperture,
                turn,
            })
        }
    }

    fn read_frames(reader: &IMFSourceReader, duration: Duration) -> Vec<Png> {
        let Some(mut layout) = select_rgb_video(reader).and_then(|()| layout_of(reader)) else {
            return Vec::new();
        };
        let mut frames = Vec::with_capacity(3);
        for at in frame_times(duration) {
            match read_frame_at(reader, at, &mut layout) {
                Some(png) => frames.push(png),
                None => warn!("voice notes: frames: a frame could not be read"),
            }
        }
        frames
    }

    /// The frame at `at` as a PNG: the first sample whose time is not before it. A seek lands
    /// on the key frame at or before the wanted time, so samples before it are decoded and
    /// dropped. The latest of them is the answer when the video ends first, or the limits of
    /// the search (reads and time) run out.
    fn read_frame_at(reader: &IMFSourceReader, at: Duration, layout: &mut Layout) -> Option<Png> {
        let video = stream(MF_SOURCE_READER_FIRST_VIDEO_STREAM);
        let wanted = i64::try_from(at.as_nanos() * TICKS_PER_SECOND / 1_000_000_000).ok()?;
        let deadline = Instant::now() + MAX_SEARCH_PER_FRAME;
        let mut latest: Option<(IMFSample, Layout)> = None;
        // SAFETY: the reader is alive.
        unsafe {
            step(
                reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(wanted)),
                "could not seek",
            )?;
            for _ in 0..MAX_READS_PER_FRAME {
                if Instant::now() >= deadline {
                    break;
                }
                let mut flags = 0u32;
                let mut time = 0i64;
                let mut sample = None;
                step(
                    reader.ReadSample(
                        video,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut time),
                        Some(&mut sample),
                    ),
                    "could not read",
                )?;
                if flags & READER_ERROR != 0 {
                    return None;
                }
                if flags & READER_TYPE_CHANGED != 0 {
                    *layout = layout_of(reader)?;
                }
                if let Some(sample) = sample {
                    if time >= wanted {
                        return sample_to_png(&sample, layout);
                    }
                    latest = Some((sample, *layout));
                }
                if flags & READER_END_OF_STREAM != 0 {
                    break;
                }
            }
        }
        let (sample, layout) = latest?;
        sample_to_png(&sample, &layout)
    }

    /// The picture in a decoded sample, as a PNG.
    fn sample_to_png(sample: &IMFSample, layout: &Layout) -> Option<Png> {
        // SAFETY: the buffer is locked only while its bytes are copied out.
        let cropped = unsafe {
            let buffer = step(sample.ConvertToContiguousBuffer(), "no buffer")?;
            let mut data = std::ptr::null_mut();
            let mut length = 0u32;
            step(
                buffer.Lock(&mut data, None, Some(&mut length)),
                "could not lock the buffer",
            )?;
            // A buffer that locked without memory is a frame we can't read.
            let cropped = (!data.is_null()).then(|| {
                let bytes = std::slice::from_raw_parts(data, length as usize);
                crop_to_bgra(
                    bytes,
                    layout.stride,
                    layout.width,
                    layout.height,
                    layout.aperture,
                )
            });
            let _ = buffer.Unlock();
            cropped.flatten()
        };
        let (bgra, width, height) = cropped?;
        to_png_turned(&bgra, width, height, layout.turn)
    }
}

/// The length and sound track of a video file; `None` when Media Foundation cannot open it.
#[cfg(windows)]
pub(crate) fn video_info(path: &Path) -> Option<VideoInfo> {
    mf::video_info(path)
}

/// Up to three frames of a video file of the given length (see [`frame_times`]); fewer, down to
/// none, when some cannot be read.
#[cfg(windows)]
pub(crate) fn video_frames(path: &Path, duration: Duration) -> Vec<Png> {
    mf::video_frames(path, duration)
}

#[cfg(not(windows))]
pub(crate) fn video_info(_path: &Path) -> Option<VideoInfo> {
    None
}

#[cfg(not(windows))]
pub(crate) fn video_frames(_path: &Path, _duration: Duration) -> Vec<Png> {
    Vec::new()
}

/// What the screen showed around one grab of a sticker's area: every fact [`keep`] needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Look {
    /// The sticker's top-level window is the foreground window.
    pub root_in_front: bool,
    /// The window under the pointer belongs to that same top-level window.
    pub point_hits_root: bool,
    /// Where the sticker's area is now; `None` when it cannot be found any more.
    pub area_now: Option<Rect>,
    /// Where the area was when the listen began.
    pub area_then: Rect,
    /// Our own card, when it is on screen.
    pub card: Option<Rect>,
}

/// Whether two rectangles share at least one pixel (right and bottom exclusive).
fn overlaps(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether a frame taken at this look shows the sticker in plain view: its window in front, under
/// the pointer, unmoved, and not covered by our own card.
pub(crate) fn keep(look: &Look) -> bool {
    look.root_in_front
        && look.point_hits_root
        && look.area_now == Some(look.area_then)
        && look.card.is_none_or(|card| !overlaps(card, look.area_then))
}

/// The first, the middle (`len / 2`) and the last of `kept`; fewer when fewer were kept.
pub(crate) fn pick_three<T: Clone>(kept: &[T]) -> Vec<T> {
    let Some(last) = kept.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut indices = vec![0, kept.len() / 2, last];
    indices.dedup();
    indices.into_iter().map(|i| kept[i].clone()).collect()
}

#[cfg(windows)]
mod screen {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        HBITMAP, HDC, HGDIOBJ, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetForegroundWindow, WindowFromPoint, GA_ROOT,
    };

    use super::{Look, Rect};

    /// The largest side of an area to copy, far above any sticker: bounds the bitmap a bad
    /// UI Automation rectangle could ask for (16 MB at most).
    const MAX_SIDE: i64 = 2048;

    /// The GDI objects of one grab, each released when this is dropped, on every path.
    struct Gdi {
        screen: HDC,
        memory: HDC,
        bitmap: HBITMAP,
        /// The bitmap `memory` held before ours was selected into it.
        previous: HGDIOBJ,
    }

    impl Gdi {
        fn new(width: i32, height: i32) -> Option<Gdi> {
            // SAFETY: each object made below is owned by the value returned, or released here
            // when a later step fails.
            unsafe {
                let screen = GetDC(None);
                if screen.is_invalid() {
                    return None;
                }
                let memory = CreateCompatibleDC(Some(screen));
                if memory.is_invalid() {
                    ReleaseDC(None, screen);
                    return None;
                }
                let bitmap = CreateCompatibleBitmap(screen, width, height);
                if bitmap.is_invalid() {
                    let _ = DeleteDC(memory);
                    ReleaseDC(None, screen);
                    return None;
                }
                let previous = SelectObject(memory, bitmap.into());
                Some(Gdi {
                    screen,
                    memory,
                    bitmap,
                    previous,
                })
            }
        }
    }

    impl Drop for Gdi {
        fn drop(&mut self) {
            // SAFETY: the handles were made in `new` and are released once, the bitmap after it
            // is deselected from the memory DC.
            unsafe {
                SelectObject(self.memory, self.previous);
                let _ = DeleteObject(self.bitmap.into());
                let _ = DeleteDC(self.memory);
                ReleaseDC(None, self.screen);
            }
        }
    }

    /// A copy of `area` of the screen as `(BGRA bytes, width, height)`, rows packed top-down, in
    /// physical pixels (the process is per-monitor DPI aware); `None` for an empty or absurdly
    /// large area or when GDI refuses. The alpha byte is whatever the copy left.
    pub(super) fn grab(area: Rect) -> Option<(Vec<u8>, u32, u32)> {
        let width = i64::from(area.right) - i64::from(area.left);
        let height = i64::from(area.bottom) - i64::from(area.top);
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return None;
        }
        let (w, h) = (width as i32, height as i32);
        let gdi = Gdi::new(w, h)?;
        // SAFETY: both device contexts and the selected bitmap live as long as `gdi`.
        unsafe {
            BitBlt(
                gdi.memory,
                0,
                0,
                w,
                h,
                Some(gdi.screen),
                area.left,
                area.top,
                SRCCOPY,
            )
            .ok()?;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // Negative: rows run top-down.
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bytes = vec![0u8; width as usize * height as usize * 4];
        // GetDIBits needs the bitmap out of every device context.
        // SAFETY: `bytes` holds `h` rows of `w` 32-bit pixels, as `info` describes.
        let rows = unsafe {
            SelectObject(gdi.memory, gdi.previous);
            let rows = GetDIBits(
                gdi.memory,
                gdi.bitmap,
                0,
                h as u32,
                Some(bytes.as_mut_ptr().cast::<c_void>()),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(gdi.memory, gdi.bitmap.into());
            rows
        };
        (rows == h).then_some((bytes, w as u32, h as u32))
    }

    /// The top-level window of `hwnd`, or 0 for no window.
    fn root_of(hwnd: HWND) -> isize {
        if hwnd.0.is_null() {
            return 0;
        }
        // SAFETY: GetAncestor takes any window handle and fails with a null result.
        unsafe { GetAncestor(hwnd, GA_ROOT) }.0 as isize
    }

    /// The facts about the screen at this moment: is `root` (the sticker's top-level window)
    /// in front, and under `point`?
    pub(super) fn look(
        root: isize,
        point: (i32, i32),
        area_then: Rect,
        area_now: Option<Rect>,
        card: Option<Rect>,
    ) -> Look {
        // SAFETY: both calls only read window state and return null when there is none.
        let (foreground, under_point) = unsafe {
            (
                GetForegroundWindow(),
                WindowFromPoint(POINT {
                    x: point.0,
                    y: point.1,
                }),
            )
        };
        Look {
            root_in_front: root != 0 && root_of(foreground) == root,
            point_hits_root: root != 0 && root_of(under_point) == root,
            area_now,
            area_then,
            card,
        }
    }
}

/// A copy of `area` of the screen as `(BGRA bytes, width, height)`, rows packed top-down, in
/// physical pixels; `None` when the area is empty or GDI refuses.
#[cfg(windows)]
pub(crate) fn grab(area: Rect) -> Option<(Vec<u8>, u32, u32)> {
    screen::grab(area)
}

/// The screen's facts for [`keep`]: whether `root` (the sticker's top-level window) is in front
/// and under `point`, with the area and card as given.
#[cfg(windows)]
pub(crate) fn look(
    root: isize,
    point: (i32, i32),
    area_then: Rect,
    area_now: Option<Rect>,
    card: Option<Rect>,
) -> Look {
    screen::look(root, point, area_then, area_now, card)
}

#[cfg(not(windows))]
pub(crate) fn grab(_area: Rect) -> Option<(Vec<u8>, u32, u32)> {
    None
}

#[cfg(not(windows))]
pub(crate) fn look(
    _root: isize,
    _point: (i32, i32),
    area_then: Rect,
    area_now: Option<Rect>,
    card: Option<Rect>,
) -> Look {
    Look {
        root_in_front: false,
        point_hits_root: false,
        area_now,
        area_then,
        card,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_times_are_five_fifty_ninety_five_percent() {
        assert_eq!(
            frame_times(Duration::from_secs(10)),
            [
                Duration::from_millis(500),
                Duration::from_secs(5),
                Duration::from_millis(9500)
            ]
        );
    }

    #[test]
    fn fit_never_upscales_and_keeps_aspect() {
        assert_eq!(fit(1920, 1080, 512), (512, 288));
        assert_eq!(fit(300, 200, 512), (300, 200));
        assert_eq!(fit(10000, 1, 512), (512, 1));
        assert_eq!(fit(1080, 1920, 512), (288, 512));
    }

    #[test]
    fn png_round_trips() {
        // 4x2 BGRA: the first row red, green, blue, white; the second black and three greys.
        let colours: [[u8; 3]; 8] = [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 255],
            [0, 0, 0],
            [64, 64, 64],
            [128, 128, 128],
            [192, 192, 192],
        ];
        let bgra: Vec<u8> = colours
            .iter()
            .flat_map(|[r, g, b]| [*b, *g, *r, 0])
            .collect();
        let png = to_png(&bgra, 4, 2).expect("a PNG");
        let decoded = image::load_from_memory(&png).expect("decodes").to_rgb8();
        assert_eq!(decoded.dimensions(), (4, 2));
        let expected: Vec<u8> = colours.iter().flatten().copied().collect();
        assert_eq!(decoded.into_raw(), expected);
    }

    #[test]
    fn png_scales_a_large_frame_down() {
        let bgra = vec![200u8; 1024 * 512 * 4];
        let png = to_png(&bgra, 1024, 512).expect("a PNG");
        let decoded = image::load_from_memory(&png).expect("decodes");
        assert_eq!((decoded.width(), decoded.height()), (512, 256));
    }

    #[test]
    fn png_turns_a_frame_clockwise() {
        // Red on the left, blue on the right.
        let bgra = [0, 0, 255, 0, 255, 0, 0, 0];
        let turned = |turn| {
            let png = to_png_turned(&bgra, 2, 1, turn).expect("a PNG");
            let decoded = image::load_from_memory(&png).expect("decodes").to_rgb8();
            (decoded.dimensions(), decoded.into_raw())
        };
        let (red, blue) = ([255u8, 0, 0], [0u8, 0, 255]);
        // A quarter turn clockwise brings the left side up.
        assert_eq!(turned(Turn::Cw90), ((1, 2), [red, blue].concat()));
        assert_eq!(turned(Turn::Cw180), ((2, 1), [blue, red].concat()));
        assert_eq!(turned(Turn::Cw270), ((1, 2), [blue, red].concat()));
        assert_eq!(turned(Turn::None), ((2, 1), [red, blue].concat()));
        assert_eq!(Turn::from_degrees(90), Turn::Cw90);
        assert_eq!(Turn::from_degrees(45), Turn::None);
    }

    #[test]
    fn png_refuses_a_short_buffer() {
        assert!(to_png(&[0; 15], 2, 2).is_none());
        assert!(to_png(&[], 0, 0).is_none());
    }

    /// A 2x3 frame whose pixels are numbered 0..6 in the first byte, row by row.
    fn numbered(rows: [u8; 3], pad: usize) -> Vec<u8> {
        let mut data = Vec::new();
        for first in rows {
            for column in 0..2u8 {
                data.extend_from_slice(&[first + column, 0, 0, 0]);
            }
            data.extend(std::iter::repeat(99).take(pad));
        }
        data
    }

    fn first_bytes(bgra: &[u8]) -> Vec<u8> {
        bgra.chunks_exact(4).map(|px| px[0]).collect()
    }

    #[test]
    fn crop_reads_a_top_down_frame_as_it_is() {
        let data = numbered([0, 10, 20], 0);
        let (bgra, w, h) = crop_to_bgra(&data, 8, 2, 3, None).expect("rows");
        assert_eq!((w, h), (2, 3));
        assert_eq!(first_bytes(&bgra), [0, 1, 10, 11, 20, 21]);
    }

    #[test]
    fn crop_flips_a_bottom_up_frame_and_skips_row_padding() {
        // Stored bottom row first, each row padded by 4 bytes.
        let data = numbered([20, 10, 0], 4);
        let (bgra, _, _) = crop_to_bgra(&data, -12, 2, 3, None).expect("rows");
        assert_eq!(first_bytes(&bgra), [0, 1, 10, 11, 20, 21]);
    }

    #[test]
    fn crop_cuts_to_the_aperture() {
        let data = numbered([0, 10, 20], 0);
        let aperture = Aperture {
            x: 1,
            y: 1,
            width: 1,
            height: 2,
        };
        let (bgra, w, h) = crop_to_bgra(&data, 8, 2, 3, Some(aperture)).expect("rows");
        assert_eq!((w, h), (1, 2));
        assert_eq!(first_bytes(&bgra), [11, 21]);
        // The aperture counts from the top of the picture also when the rows are bottom-up.
        let flipped = numbered([20, 10, 0], 0);
        let (bgra, _, _) = crop_to_bgra(&flipped, -8, 2, 3, Some(aperture)).expect("rows");
        assert_eq!(first_bytes(&bgra), [11, 21]);
    }

    #[test]
    fn crop_ignores_an_aperture_outside_the_frame_and_refuses_short_data() {
        let data = numbered([0, 10, 20], 0);
        let outside = Aperture {
            x: 1,
            y: 0,
            width: 2,
            height: 3,
        };
        let (_, w, h) = crop_to_bgra(&data, 8, 2, 3, Some(outside)).expect("rows");
        assert_eq!((w, h), (2, 3));
        assert!(crop_to_bgra(&data[..20], 8, 2, 3, None).is_none());
        assert!(crop_to_bgra(&data, 4, 2, 3, None).is_none());
    }

    #[test]
    fn aperture_blob_is_read_little_endian() {
        // 1080 of 1088 rows: offsets 0, area 1920 x 1080.
        let mut blob = [0u8; 16];
        blob[8..12].copy_from_slice(&1920i32.to_le_bytes());
        blob[12..16].copy_from_slice(&1080i32.to_le_bytes());
        assert_eq!(
            aperture_from_blob(&blob),
            Some(Aperture {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080
            })
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_there_is_nothing() {
        assert!(video_info(Path::new("x.mp4")).is_none());
        assert!(video_frames(Path::new("x.mp4"), Duration::from_secs(1)).is_empty());
    }

    #[cfg(windows)]
    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "device: Media Foundation decodes the fixtures"]
    fn video_info_reads_the_fixtures() {
        let with_sound = video_info(&fixture("video_3s_h264_aac.mp4")).expect("info");
        assert!(
            (with_sound.duration.as_secs_f64() - 3.0).abs() <= 0.1,
            "{:?}",
            with_sound.duration
        );
        assert!(with_sound.has_audio);
        let silent = video_info(&fixture("video_2s_no_audio.mp4")).expect("info");
        assert!(
            (silent.duration.as_secs_f64() - 2.0).abs() <= 0.1,
            "{:?}",
            silent.duration
        );
        assert!(!silent.has_audio);
        assert!(video_info(&fixture("missing.mp4")).is_none());
    }

    #[cfg(windows)]
    fn is_red(pixel: [u8; 3]) -> bool {
        pixel[0] > 150 && pixel[1] < 90 && pixel[2] < 90
    }

    #[cfg(windows)]
    fn is_white(pixel: [u8; 3]) -> bool {
        pixel.iter().all(|&channel| channel > 235)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "device: Media Foundation decodes the fixtures"]
    fn three_frames_from_the_fixture() {
        let path = fixture("video_3s_h264_aac.mp4");
        let info = video_info(&path).expect("info");
        let frames = video_frames(&path, info.duration);
        assert_eq!(frames.len(), 3);
        // The fixture is one group of pictures with a white box moving right at 40 px per
        // second, so each frame shows the box where it is at its own time (5 %, 50 %, 95 %).
        let box_centres = [(0.15, 24), (1.5, 71), (2.85, 125)];
        let mut decoded_frames = Vec::new();
        for (png, (seconds, box_x)) in frames.iter().zip(box_centres) {
            let decoded = image::load_from_memory(png).expect("decodes").to_rgb8();
            assert_eq!(decoded.dimensions(), (160, 120));
            // smptebars: the sixth of seven bars is red in the top two thirds, and the strip
            // at the bottom has no red under it. A frame upside down fails this.
            let top = decoded.get_pixel(125, 10).0;
            let bottom = decoded.get_pixel(125, 112).0;
            assert!(is_red(top), "top is not red: {top:?}");
            assert!(!is_red(bottom), "bottom is red: {bottom:?}");
            let in_box = decoded.get_pixel(box_x, 60).0;
            assert!(
                is_white(in_box),
                "no box at {box_x} for {seconds} s: {in_box:?}"
            );
            decoded_frames.push(decoded.into_raw());
        }
        assert_ne!(decoded_frames[0], decoded_frames[1]);
        assert_ne!(decoded_frames[1], decoded_frames[2]);
        assert_ne!(decoded_frames[0], decoded_frames[2]);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "device: Media Foundation decodes the fixtures"]
    fn frames_follow_the_layout_of_a_width_that_is_not_a_multiple_of_16() {
        let path = fixture("video_854x480_h264.mp4");
        let info = video_info(&path).expect("info");
        let frames = video_frames(&path, info.duration);
        assert_eq!(frames.len(), 3);
        for png in &frames {
            let decoded = image::load_from_memory(png).expect("decodes").to_rgb8();
            // 854x480 scaled to 512 on the long side.
            assert_eq!(decoded.dimensions(), (512, 288));
            // The red bar spans x 366..439 here. Inside both of its edges and at the top and
            // lower down, so a sheared or shifted picture misses it; the bottom strip has none.
            for (x, y) in [(403, 29), (372, 100), (433, 100), (372, 170), (433, 170)] {
                let pixel = decoded.get_pixel(x, y).0;
                assert!(is_red(pixel), "({x}, {y}) is not red: {pixel:?}");
            }
            let bottom = decoded.get_pixel(403, 282).0;
            assert!(!is_red(bottom), "bottom is red: {bottom:?}");
        }
    }

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A look where every rule holds: the sticker's window in front and under the pointer, the
    /// area where it was, no card.
    fn plain_view() -> Look {
        let then = area(100, 100, 200, 200);
        Look {
            root_in_front: true,
            point_hits_root: true,
            area_now: Some(then),
            area_then: then,
            card: None,
        }
    }

    #[test]
    fn frame_is_kept_only_when_every_rule_holds() {
        assert!(keep(&plain_view()));

        let behind = Look {
            root_in_front: false,
            ..plain_view()
        };
        assert!(!keep(&behind), "root not in front");

        let covered = Look {
            point_hits_root: false,
            ..plain_view()
        };
        assert!(!keep(&covered), "something else under the pointer");

        let gone = Look {
            area_now: None,
            ..plain_view()
        };
        assert!(!keep(&gone), "the sticker's area is not found any more");

        let moved = Look {
            area_now: Some(area(101, 100, 201, 200)),
            ..plain_view()
        };
        assert!(!keep(&moved), "the area moved by 1 px");

        let resized = Look {
            area_now: Some(area(100, 100, 200, 201)),
            ..plain_view()
        };
        assert!(!keep(&resized), "the area grew by 1 px");

        // Right and bottom are exclusive: a card starting at x = 199 shares one column with the
        // area (100..200); one starting at x = 200 only touches its edge.
        let overlapping_by_one = Look {
            card: Some(area(199, 50, 300, 150)),
            ..plain_view()
        };
        assert!(!keep(&overlapping_by_one), "card overlapping by 1 px");
        let overlapping_rows = Look {
            card: Some(area(50, 199, 150, 300)),
            ..plain_view()
        };
        assert!(!keep(&overlapping_rows), "card overlapping by 1 row");
        let inside = Look {
            card: Some(area(120, 120, 130, 130)),
            ..plain_view()
        };
        assert!(!keep(&inside), "card inside the area");

        for touching in [
            area(200, 100, 300, 200), // right edge
            area(0, 100, 100, 200),   // left edge
            area(100, 200, 200, 300), // bottom edge
            area(100, 0, 200, 100),   // top edge
        ] {
            let look = Look {
                card: Some(touching),
                ..plain_view()
            };
            assert!(keep(&look), "a card that only touches an edge is kept");
        }
        let far = Look {
            card: Some(area(500, 500, 600, 600)),
            ..plain_view()
        };
        assert!(keep(&far), "a card elsewhere on the screen");
    }

    #[test]
    fn three_frames_are_first_middle_last() {
        let seven: Vec<u32> = (0..7).collect();
        assert!(pick_three::<u32>(&[]).is_empty());
        assert_eq!(pick_three(&[10]), vec![10]);
        assert_eq!(pick_three(&[10, 11]), vec![10, 11]);
        assert_eq!(pick_three(&[10, 11, 12]), vec![10, 11, 12]);
        assert_eq!(pick_three(&seven), vec![0, 3, 6]);
        assert_eq!(pick_three(&seven[..4]), vec![0, 2, 3]);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "device: copies a small area of the real screen (the bytes are never kept)"]
    fn grab_returns_the_requested_size() {
        let (bytes, width, height) = grab(area(0, 0, 64, 48)).expect("grab");
        assert_eq!((width, height), (64, 48));
        assert_eq!(bytes.len(), 64 * 48 * 4);
    }

    #[cfg(windows)]
    #[test]
    fn grab_refuses_an_empty_area() {
        assert!(grab(area(10, 10, 10, 50)).is_none());
        assert!(grab(area(10, 10, 5, 5)).is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn off_windows_the_screen_is_never_in_plain_view() {
        assert!(grab(area(0, 0, 64, 48)).is_none());
        let look = look(1, (0, 0), area(0, 0, 1, 1), None, None);
        assert!(!keep(&look));
    }
}

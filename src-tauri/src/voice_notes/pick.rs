//! Finding the WhatsApp voice note under the pointer, and saving it through WhatsApp's own
//! "Download" menu item. Pure logic over the [`Tree`] trait and a clock: the real UI Automation
//! tree is in `pick_uia`; the tests use a fake tree and a fake clock.
//!
//! The pick reads only control types, rectangles, a slider's value or range and the names of
//! buttons and menu items it compares with known labels. It never reads message text: a chat
//! row's name is its message, so [`Tree::name`] is only ever called on a [`LABELLED`] control
//! type, and the real tree fetches no other element's name (see [`Tree`]).
//!
//! What is under the pointer ([`find_target`]) is one of five things: in WhatsApp a voice note,
//! a sound sticker or a single video (an album and a photo are nothing to act on); in
//! Instagram's chat the voice message's player; in Telegram Web a round video or a voice
//! message. In Instagram every message bubble and chat is a `Button` named with its text, so
//! there the pick reads button names only among the direct children of the element it has
//! already identified by control types alone as the player ([`Tree::child_buttons`]), and
//! never invokes anything: "Ver transcripción" is not in the label tables, so it can be neither
//! found nor pressed. In Telegram the pick reads no name at all, only class names (the page's
//! code), and Telegram's "Transcribe audio" is never a target.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md §1 and §5.3,
//! docs/superpowers/specs/2026-12-08-stickers-videos-design.md §5.3, and
//! docs/superpowers/specs/2026-12-14-telegram-web-design.md.

use std::cell::Cell;
use std::time::{Duration, Instant, SystemTime};

use super::files::Kind;
use crate::vocabulary::capture::Rect;

/// UIA control type ids (`UIA_ButtonControlTypeId` and so on), here so the pure logic builds
/// without the Windows SDK. A test pins them to the SDK.
pub(crate) const BUTTON: i32 = 50000;
pub(crate) const IMAGE: i32 = 50006;
pub(crate) const MENU: i32 = 50009;
pub(crate) const MENU_ITEM: i32 = 50011;
pub(crate) const RADIO_BUTTON: i32 = 50013;
pub(crate) const SLIDER: i32 = 50015;
/// Used by the tests' fixtures.
#[cfg(test)]
pub(crate) const GROUP: i32 = 50026;
pub(crate) const DATA_ITEM: i32 = 50029;
pub(crate) const DOCUMENT: i32 = 50030;

/// The control types whose names the pick reads, to compare them with known labels. Nothing
/// else's name is read: a chat row's name is its sender, message text and time.
pub(crate) const LABELLED: [i32; 2] = [BUTTON, MENU_ITEM];

/// Whether elements of `control_type` have their name read ([`LABELLED`]).
pub(crate) fn is_labelled(control_type: i32) -> bool {
    LABELLED.contains(&control_type)
}

/// Labels of the button that opens a message's menu. The Spanish one is from the probe, the
/// English one is provisional until checked on the device.
pub(crate) const OPTIONS_LABELS: [&str; 2] = ["Abrir opciones del mensaje", "Open message options"];
/// Labels of the menu item that saves the voice note.
pub(crate) const DOWNLOAD_LABELS: [&str; 2] = ["Descargar", "Download"];
/// Labels of a sound sticker's sound button (WhatsApp). The English one is provisional until
/// checked on the device.
pub(crate) const STICKER_SOUND_LABELS: [&str; 2] = ["Sonido del sticker", "Sticker sound"];
/// How a sticker's picture button is named (WhatsApp, es and en): "Sticker" and its tags, or
/// "Sticker sin etiquetas" with none. Matched only on big buttons of a row the pick holds.
pub(crate) const STICKER_PICTURE_PREFIX: &str = "Sticker";
/// Labels of the play button of Instagram's voice message player. The English one is
/// provisional until checked on the device.
pub(crate) const PLAY_LABELS: [&str; 2] = ["Reproducir", "Play"];

/// The least size, in px on each side, of the image a sticker or a photo or video thumbnail
/// shows (WhatsApp's icons and avatars are smaller).
const MIN_IMAGE: i32 = 100;
/// How far up from the hit the walk goes to find Instagram's player.
const MAX_PLAYER_PARENTS: usize = 4;

/// From the press, how long finding the note may take.
pub(crate) const FIND_BUDGET: Duration = Duration::from_millis(400);
/// From the options button's invoke, how long the menu has to show its Download item.
pub(crate) const MENU_BUDGET: Duration = Duration::from_secs(1);
/// From the press, when the pick is given up: past it nothing is read or invoked.
pub(crate) const ABANDON_AFTER: Duration = Duration::from_secs(3);
/// Between two looks for the menu.
const MENU_POLL: Duration = Duration::from_millis(50);

/// How far up from the hit the walk goes to find the row.
const MAX_PARENTS: usize = 12;
/// How far up from the row the walk goes to find the chat's document. Rows may sit deep below
/// it and the depth is unmeasured; the bound only stops a cycle or a runaway tree.
const MAX_DOCUMENT_PARENTS: usize = 64;

/// Browsers whose window title says whether WhatsApp Web is open.
const BROWSERS: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"];
/// Browsers whose audio the app can listen to (spec §5.5): Chromium's, one process per window.
const LISTENING_BROWSERS: [&str; 3] = ["chrome.exe", "msedge.exe", "brave.exe"];
const WHATSAPP_DESKTOP: &str = "WhatsApp.Root.exe";

/// Where the pointer is: the sites the shortcut works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Site {
    WhatsApp,
    Instagram,
    Telegram,
}

/// The site the process `exe` (image name) with window `title` shows, if it is one of ours:
/// WhatsApp's desktop app or a browser whose title says WhatsApp, or a Chromium browser whose
/// title says Instagram or Telegram.
pub(crate) fn site_of(exe: &str, title: &str) -> Option<Site> {
    if exe.eq_ignore_ascii_case(WHATSAPP_DESKTOP) {
        return Some(Site::WhatsApp);
    }
    let title = title.to_lowercase();
    if BROWSERS.iter().any(|b| exe.eq_ignore_ascii_case(b)) && title.contains("whatsapp") {
        return Some(Site::WhatsApp);
    }
    if !listens_in(exe) {
        return None;
    }
    if title.contains("instagram") {
        Some(Site::Instagram)
    } else {
        title.contains("telegram").then_some(Site::Telegram)
    }
}

/// Whether the app can listen to the sound of the process `exe` (image name).
pub(crate) fn listens_in(exe: &str) -> bool {
    LISTENING_BROWSERS
        .iter()
        .any(|b| exe.eq_ignore_ascii_case(b))
}

/// `m:ss` or `h:mm:ss` in seconds.
pub(crate) fn parse_clock(text: &str) -> Option<u32> {
    let mut parts = Vec::with_capacity(3);
    for part in text.trim().split(':') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(part.parse::<u64>().ok()?);
    }
    let secs = match parts[..] {
        [m, s] => m.checked_mul(60)?.checked_add(s)?,
        [h, m, s] => h
            .checked_mul(3600)?
            .checked_add(m.checked_mul(60)?)?
            .checked_add(s)?,
        _ => return None,
    };
    u32::try_from(secs).ok()
}

/// The length of a voice note from its slider's value, `position/length` (`0:00/1:34` is 94
/// seconds). Anything else, such as a lone `0:12`, is not a voice note's slider.
pub(crate) fn parse_length(slider_value: &str) -> Option<u32> {
    let (position, length) = slider_value.split_once('/')?;
    parse_clock(position)?;
    parse_clock(length)
}

/// The accessibility tree as the search needs it. An element is a cheap handle; `at`, `parent`,
/// `find_all` and `children` return elements with control type and rectangle already cached,
/// and `find_all` for a [`LABELLED`] control type and `child_buttons` their name too. No other
/// element's name is fetched: the element under the pointer, its ancestors, the rows and
/// sliders searched and the children walked carry none.
pub(crate) trait Tree {
    type El: Clone;
    fn at(&self, x: i32, y: i32) -> Option<Self::El>;
    fn control_type(&self, e: &Self::El) -> Option<i32>;
    /// The name of a button or menu item that `find_all` or `child_buttons` returned, to
    /// compare with known labels. Called on nothing else; an implementation gives no name for
    /// any other control type (the fake tree in the tests panics).
    fn name(&self, e: &Self::El) -> Option<String>;
    fn rect(&self, e: &Self::El) -> Option<Rect>;
    fn parent(&self, e: &Self::El) -> Option<Self::El>;
    fn find_all(&self, root: &Self::El, control_type: i32) -> Vec<Self::El>;
    /// The direct children of `e` with control type and rectangle cached, never their names:
    /// at Instagram's walk height the siblings are message bubbles and chats named with their
    /// text, and a request for names would copy that text into this process.
    fn children(&self, e: &Self::El) -> Vec<Self::El>;
    /// The direct `Button` children of `e` with their names cached. Called only on the element
    /// already identified as Instagram's player.
    fn child_buttons(&self, e: &Self::El) -> Vec<Self::El>;
    fn value(&self, e: &Self::El) -> Option<String>;
    /// The element's class name, cached with its control type and rectangle. On a web page it
    /// is the HTML `class` attribute: the site's code, never what a user wrote. Only Telegram's
    /// pick reads it.
    fn class_name(&self, e: &Self::El) -> Option<String>;
    /// Every element under `e`, with control type, rectangle and class name cached, never
    /// their names. Called only on a Telegram message bubble and the player bar.
    fn descendants(&self, e: &Self::El) -> Vec<Self::El>;
    /// A slider's `RangeValue`: its value and its maximum.
    fn range(&self, e: &Self::El) -> Option<(f64, f64)>;
    fn invoke(&self, e: &Self::El) -> bool;
}

/// A voice note found under the pointer.
pub(crate) struct Note<E> {
    pub row: E,
    /// The chat's document: the menu opens under it.
    pub document: E,
    pub length_secs: Option<u32>,
    /// Where the card goes beside: the slider's parent (the bubble), else the row.
    pub bubble: Rect,
}

/// A sound sticker found under the pointer, for the listen on the worker that found it.
pub(crate) struct Sticker<E> {
    /// The sticker's sound button.
    pub sound: E,
    /// The row's button that shows the sticker's picture: its rectangle is re-read while
    /// listening, to keep only frames where the sticker hasn't moved.
    pub picture: E,
    /// The sticker's picture, where frames are taken from.
    pub area: Rect,
    pub bubble: Rect,
}

/// Instagram's voice message player found under the pointer, for the listen on the worker
/// that found it.
pub(crate) struct Player<E> {
    pub play: E,
    pub slider: E,
    pub bubble: Rect,
}

/// A Telegram Web round video or voice message found under the pointer, for the listen on the
/// worker that found it. Its player bar only appears once it plays, so the listen finds the
/// bar's slider and Close button under `document` then ([`telegram_slider`],
/// [`telegram_close`]).
pub(crate) struct TelegramItem<E> {
    /// What plays it: the round's canvas, or the voice message's play toggle.
    pub press: E,
    /// The chat's document: the player bar appears under it.
    pub document: E,
    /// [`Kind::Video`] for a round video, [`Kind::VoiceMessage`] for a voice message.
    pub kind: Kind,
    /// The message bubble, where the card goes beside.
    pub bubble: Rect,
    /// A round video's picture, where frames are taken from; `None` for a voice message.
    pub area: Option<Rect>,
}

/// What is under the pointer.
pub(crate) enum Target<E> {
    VoiceNote(Note<E>),
    /// A single video: saved like a voice note.
    Video(Note<E>),
    Sticker(Sticker<E>),
    Player(Player<E>),
    Telegram(TelegramItem<E>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Miss {
    /// The pointer is not on anything to transcribe.
    NotANote,
    /// An album: its menu may download every item, so nothing is invoked.
    Album,
    /// A sticker in a browser the app can't listen to.
    NoListen,
    /// A sticker with no sound button: nothing to hear.
    SilentSticker,
    /// The note was found but WhatsApp's Download item was not reached.
    CouldNotSave,
    /// The browser did not answer before [`ABANDON_AFTER`]: the pick was given up. Nothing is
    /// retried, since the chat may have scrolled and another note may be under the pointer.
    Slow,
}

/// When each step of a pick finished, in ms from the press; `None` for a step not reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Stages {
    /// The element under the pointer came back.
    pub point: Option<u128>,
    /// The voice note was found.
    pub found: Option<u128>,
    /// The menu showed its Download item.
    pub menu: Option<u128>,
    /// Download was invoked.
    pub download: Option<u128>,
}

/// Every stage of one press, in ms from the press, for the one debug line each press logs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PressTimings {
    /// The busy and model checks were done.
    pub checks: Option<u128>,
    /// The WhatsApp window under the pointer was looked up.
    pub window: Option<u128>,
    /// The worker took the job.
    pub queued: Option<u128>,
    pub stages: Stages,
}

impl PressTimings {
    /// The debug line: numbers and `-` only, never coordinates, names or labels.
    pub(crate) fn line(&self) -> String {
        fn ms(at: Option<u128>) -> String {
            at.map_or_else(|| "-".to_string(), |ms| ms.to_string())
        }
        format!(
            "voice notes: pick stages ms: checks={} window={} queued={} point={} found={} menu={} download={}",
            ms(self.checks),
            ms(self.window),
            ms(self.queued),
            ms(self.stages.point),
            ms(self.stages.found),
            ms(self.stages.menu),
            ms(self.stages.download),
        )
    }
}

fn contains(r: Rect, x: i32, y: i32) -> bool {
    r.left <= x && x < r.right && r.top <= y && y < r.bottom
}

fn area(r: Rect) -> i64 {
    i64::from(r.right - r.left) * i64::from(r.bottom - r.top)
}

/// The first ancestor of `from` (not `from` itself) of control type `want`, within
/// [`MAX_DOCUMENT_PARENTS`] steps.
fn ancestor<T: Tree>(t: &T, from: &T::El, want: i32) -> Option<T::El> {
    let mut at = from.clone();
    for _ in 0..MAX_DOCUMENT_PARENTS {
        at = t.parent(&at)?;
        if t.control_type(&at) == Some(want) {
            return Some(at);
        }
    }
    None
}

/// The chat row under (x, y) and the chat's document.
fn find_row<T: Tree>(t: &T, x: i32, y: i32) -> Result<(T::El, T::El), Miss> {
    let hit = t.at(x, y).ok_or(Miss::NotANote)?;

    // Walk up from the hit (step 0) to a row, or to the document when the hit missed the rows.
    let mut row = None;
    let mut document = None;
    let mut at = hit;
    for step in 0..=MAX_PARENTS {
        match t.control_type(&at) {
            Some(DATA_ITEM) => {
                row = Some(at.clone());
                break;
            }
            Some(DOCUMENT) => {
                document = Some(at.clone());
                break;
            }
            _ => {}
        }
        if step == MAX_PARENTS {
            break;
        }
        match t.parent(&at) {
            Some(p) => at = p,
            None => break,
        }
    }

    match (row, document) {
        (Some(row), _) => {
            let document = ancestor(t, &row, DOCUMENT).ok_or(Miss::NotANote)?;
            Ok((row, document))
        }
        (None, Some(document)) => {
            // Hit-testing over a waveform often returns the document: take the row whose
            // rectangle holds the pointer (the smallest, should rows ever nest).
            let row = t
                .find_all(&document, DATA_ITEM)
                .into_iter()
                .filter_map(|r| {
                    t.rect(&r)
                        .filter(|&b| contains(b, x, y))
                        .map(|b| (area(b), r))
                })
                .min_by_key(|(a, _)| *a)
                .map(|(_, r)| r)
                .ok_or(Miss::NotANote)?;
            Ok((row, document))
        }
        (None, None) => Err(Miss::NotANote),
    }
}

/// Where a card goes beside: the parent of `anchor` (the bubble), else the row, else `anchor`.
fn bubble_of<T: Tree>(t: &T, anchor: &T::El, row: &T::El) -> Option<Rect> {
    t.parent(anchor)
        .and_then(|p| t.rect(&p))
        .or_else(|| t.rect(row))
        .or_else(|| t.rect(anchor))
}

/// The row as a voice note: it holds a slider whose value reads position/length.
fn voice_note<T: Tree>(t: &T, row: &T::El, document: &T::El) -> Option<Note<T::El>> {
    let (slider, length) = t.find_all(row, SLIDER).into_iter().find_map(|s| {
        let length = parse_length(&t.value(&s)?)?;
        Some((s, length))
    })?;
    Some(Note {
        row: row.clone(),
        document: document.clone(),
        length_secs: Some(length),
        bubble: bubble_of(t, &slider, row)?,
    })
}

/// Whether `r` is an image big enough to be a sticker or a thumbnail.
fn is_big(r: Rect) -> bool {
    r.right - r.left >= MIN_IMAGE && r.bottom - r.top >= MIN_IMAGE
}

/// Whether `button` contains an image of at least [`MIN_IMAGE`] px on each side.
fn holds_big_image<T: Tree>(t: &T, button: &T::El) -> bool {
    // A button smaller than the image can't hold it: spare the search.
    if t.rect(button).is_some_and(|r| !is_big(r)) {
        return false;
    }
    t.find_all(button, IMAGE)
        .iter()
        .any(|image| t.rect(image).is_some_and(is_big))
}

/// The row as a sound sticker, a single video, an album or a photo, when it is not a voice note.
fn media_row<T: Tree>(
    t: &T,
    row: &T::El,
    document: &T::El,
    exe_listens: bool,
) -> Result<Target<T::El>, Miss> {
    let buttons: Vec<(T::El, Option<String>)> = t
        .find_all(row, BUTTON)
        .into_iter()
        .map(|b| {
            let name = t.name(&b);
            (b, name)
        })
        .collect();
    let is_sound = |name: &Option<String>| {
        name.as_deref()
            .is_some_and(|n| STICKER_SOUND_LABELS.contains(&n))
    };
    let duration = |name: &Option<String>| name.as_deref().and_then(parse_clock);

    // No big image in the row at all: no sticker's picture, no photo.
    let any_big_image = || {
        t.find_all(row, IMAGE)
            .iter()
            .any(|image| t.rect(image).is_some_and(is_big))
    };

    if let Some(sound) = buttons.iter().position(|(_, name)| is_sound(name)) {
        if !exe_listens {
            return Err(Miss::NoListen);
        }
        // The picture: the other button holding a big image, else (an animated sticker, drawn
        // with no Image element) the other button that is itself big.
        let others = || {
            buttons
                .iter()
                .enumerate()
                .filter(move |(i, _)| *i != sound)
                .map(|(_, (b, _))| b)
        };
        let picture = others()
            .find(|b| holds_big_image(t, b))
            .or_else(|| others().find(|b| t.rect(b).is_some_and(is_big)))
            .ok_or(Miss::NotANote)?;
        let area = t.rect(picture).ok_or(Miss::NotANote)?;
        let bubble = bubble_of(t, picture, row).ok_or(Miss::NotANote)?;
        return Ok(Target::Sticker(Sticker {
            sound: buttons[sound].0.clone(),
            picture: picture.clone(),
            area,
            bubble,
        }));
    }

    // No sound button, but a sticker's picture: a big button named "Sticker…" (a still sticker
    // holds a big image, an animated one is itself big). A small one is a sender's name.
    let is_sticker = |(b, name): &(T::El, Option<String>)| {
        name.as_deref()
            .is_some_and(|n| n.starts_with(STICKER_PICTURE_PREFIX))
            && t.rect(b).is_some_and(is_big)
    };
    if buttons.iter().any(is_sticker) {
        return Err(Miss::SilentSticker);
    }

    // Media buttons: each one with a duration for a name, and each other one with a big image.
    let durations: Vec<(&T::El, u32)> = buttons
        .iter()
        .filter_map(|(b, name)| Some((b, duration(name)?)))
        .collect();
    let pictures = if any_big_image() {
        buttons
            .iter()
            .filter(|(_, name)| duration(name).is_none())
            .filter(|(b, _)| holds_big_image(t, b))
            .count()
    } else {
        0
    };
    match (durations.len(), pictures) {
        (1, 0) => {
            let (button, length) = durations[0];
            Ok(Target::Video(Note {
                row: row.clone(),
                document: document.clone(),
                length_secs: Some(length),
                bubble: bubble_of(t, button, row).ok_or(Miss::NotANote)?,
            }))
        }
        (0, 0) | (0, 1) => Err(Miss::NotANote),
        _ => Err(Miss::Album),
    }
}

/// Instagram's voice message player under (x, y). From the hit, walk up at most
/// [`MAX_PLAYER_PARENTS`] parents to the first element whose direct children include a slider
/// and a button, judged by control types alone; that element is the player. Only its direct
/// buttons have their names read, and one must be a play label.
fn instagram_player<T: Tree>(t: &T, x: i32, y: i32) -> Result<Player<T::El>, Miss> {
    let hit = t.at(x, y).ok_or(Miss::NotANote)?;
    let mut at = hit;
    let (player, slider) = 'walk: {
        for step in 0..=MAX_PLAYER_PARENTS {
            let kids = t.children(&at);
            let slider = kids
                .iter()
                .find(|k| t.control_type(k) == Some(SLIDER))
                .cloned();
            let has_button = kids.iter().any(|k| t.control_type(k) == Some(BUTTON));
            if let (Some(slider), true) = (slider, has_button) {
                break 'walk (at, slider);
            }
            if step == MAX_PLAYER_PARENTS {
                break;
            }
            at = t.parent(&at).ok_or(Miss::NotANote)?;
        }
        return Err(Miss::NotANote);
    };

    let play = t
        .child_buttons(&player)
        .into_iter()
        .find(|b| named_in(t, b, &PLAY_LABELS))
        .ok_or(Miss::NotANote)?;
    let bubble = t
        .rect(&player)
        .or_else(|| t.rect(&slider))
        .ok_or(Miss::NotANote)?;
    // The card stays beside what the user pointed at, even when the quote's message is heard.
    let (play, slider) = quoted_message(t, &player, &slider).unwrap_or((play, slider));
    Ok(Player {
        play,
        slider,
        bubble,
    })
}

/// How close two sliders' maximums are, in seconds, to be the same message's length.
const SAME_LENGTH: f64 = 0.05;

/// The message a quoted voice message stands for, as (its play button, its slider). A reply
/// that quotes a voice message shows a small copy of its player with the play button alone,
/// and pressing it plays nothing (seen live in Chrome, 2026-12-11), while the message's own
/// player has more buttons. So when `player` has one button, the chat's other players are
/// searched for the one of the same length with more than one button; with exactly one, that
/// is the message. Otherwise `None`, and the pointed player is pressed as it is. Control types
/// and lengths decide; only the found player's own buttons have their names read.
fn quoted_message<T: Tree>(t: &T, player: &T::El, slider: &T::El) -> Option<(T::El, T::El)> {
    let buttons = |p: &T::El| {
        t.children(p)
            .iter()
            .filter(|k| t.control_type(k) == Some(BUTTON))
            .count()
    };
    if buttons(player) != 1 {
        return None;
    }
    let (_, length) = t.range(slider)?;
    if length <= 0.0 {
        return None;
    }
    let chat = ancestor(t, player, DOCUMENT)?;
    let mut found = t
        .find_all(&chat, SLIDER)
        .into_iter()
        .filter(|s| {
            t.range(s)
                .is_some_and(|(_, max)| (max - length).abs() <= SAME_LENGTH)
        })
        .filter_map(|s| Some((t.parent(&s)?, s)))
        .filter(|(p, _)| buttons(p) > 1);
    let (message, slider) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let play = t
        .child_buttons(&message)
        .into_iter()
        .find(|b| named_in(t, b, &PLAY_LABELS))?;
    log::info!("voice notes: a quoted voice message; listening to the message it quotes");
    Some((play, slider))
}

/// Telegram Web's class names the pick relies on (Telegram Web K, read on the device
/// 2026-12-14). Classes, not labels: Telegram translates its labels, and reading no
/// name at all keeps every message's text out of this process.
mod telegram {
    /// A message's bubble.
    pub const BUBBLE: &str = "bubble";
    /// On a bubble: a round video message.
    pub const ROUND: &str = "round";
    /// The round's picture, which plays it when pressed.
    pub const ROUND_CANVAS: &str = "video-round-canvas";
    /// On a bubble: a voice message. (Its `audio-element`, classed `audio is-voice` in tweb's
    /// source, is not in the tree: its parts are the bubble's own children.)
    pub const VOICE: &str = "voice-message";
    /// The voice message's play toggle.
    pub const TOGGLE: &str = "audio-toggle";
    /// The player bar Telegram shows at the top of the chat while a message plays.
    pub const PLAYER: &str = "pinned-audio";
    /// The bar's progress line, the parent of its slider.
    pub const PROGRESS: &str = "pinned-audio-progress";
    /// The bar's Close button: it stops whatever plays and hides the bar.
    pub const CLOSE: &str = "pinned-audio-close";
    /// The bar's playback speed button, the bar's only menu button: it opens the speed menu.
    pub const SPEED_BUTTON: &str = "btn-menu-toggle";
    /// The speed menu, once open: a `Menu` under the document.
    pub const SPEED_MENU: &str = "playback-rate-menu";
}

/// Telegram's playback speeds, in the order of its speed menu's items (`PLAYBACK_RATES` in
/// tweb's `playbackRateButton.ts`, and the order seen on the device).
pub(crate) const TELEGRAM_SPEEDS: [f64; 4] = [0.5, 1.0, 1.5, 2.0];

/// How far up from the slider the walk goes to find Telegram's player bar.
const MAX_PLAYER_BAR_PARENTS: usize = 3;

/// Whether `e`'s class name holds `token` as a whole word.
fn has_class<T: Tree>(t: &T, e: &T::El, token: &str) -> bool {
    t.class_name(e)
        .is_some_and(|class| class.split_ascii_whitespace().any(|c| c == token))
}

/// The first of `e`'s descendants whose class holds `token`.
fn descendant_with<T: Tree>(t: &T, e: &T::El, token: &str) -> Option<T::El> {
    t.descendants(e)
        .into_iter()
        .find(|d| has_class(t, d, token))
}

/// Telegram Web's round video or voice message under (x, y): from the hit, walk up at most
/// [`MAX_PARENTS`] parents to the message's bubble (class `bubble`). A bubble of class `round`
/// plays through its canvas; one of class `voice-message` through its play toggle. Nothing else in
/// the bubble is a target, so Telegram's "Transcribe audio" button can't be pressed. Control
/// types, rectangles and class names only: no name is read.
fn telegram_item<T: Tree>(t: &T, x: i32, y: i32) -> Result<TelegramItem<T::El>, Miss> {
    let mut at = t.at(x, y).ok_or(Miss::NotANote)?;
    let bubble = 'walk: {
        for step in 0..=MAX_PARENTS {
            if has_class(t, &at, telegram::BUBBLE) {
                break 'walk at;
            }
            if step == MAX_PARENTS || t.control_type(&at) == Some(DOCUMENT) {
                break;
            }
            at = t.parent(&at).ok_or(Miss::NotANote)?;
        }
        return Err(Miss::NotANote);
    };
    let document = ancestor(t, &bubble, DOCUMENT).ok_or(Miss::NotANote)?;
    let bubble_rect = t.rect(&bubble).ok_or(Miss::NotANote)?;
    if has_class(t, &bubble, telegram::ROUND) {
        let canvas = descendant_with(t, &bubble, telegram::ROUND_CANVAS).ok_or(Miss::NotANote)?;
        let area = t.rect(&canvas);
        return Ok(TelegramItem {
            press: canvas,
            document,
            kind: Kind::Video,
            bubble: bubble_rect,
            area,
        });
    }
    if !has_class(t, &bubble, telegram::VOICE) {
        return Err(Miss::NotANote);
    }
    let toggle = descendant_with(t, &bubble, telegram::TOGGLE).ok_or(Miss::NotANote)?;
    Ok(TelegramItem {
        press: toggle,
        document,
        kind: Kind::VoiceMessage,
        bubble: bubble_rect,
        area: None,
    })
}

/// Telegram's player bar around `e`: its nearest ancestor of class `pinned-audio`, within
/// [`MAX_PLAYER_BAR_PARENTS`].
fn player_bar<T: Tree>(t: &T, e: &T::El) -> Option<T::El> {
    let mut at = e.clone();
    for _ in 0..MAX_PLAYER_BAR_PARENTS {
        at = t.parent(&at)?;
        if has_class(t, &at, telegram::PLAYER) {
            return Some(at);
        }
    }
    None
}

/// The slider of Telegram's player bar under `document`, once a message plays: the `Slider`
/// whose parent is the bar's progress line. Its range is the position and the length, in
/// seconds.
pub(crate) fn telegram_slider<T: Tree>(t: &T, document: &T::El) -> Option<T::El> {
    t.find_all(document, SLIDER).into_iter().find(|s| {
        t.parent(s)
            .is_some_and(|p| has_class(t, &p, telegram::PROGRESS))
    })
}

/// The Close button of the player bar that holds `slider`.
pub(crate) fn telegram_close<T: Tree>(t: &T, slider: &T::El) -> Option<T::El> {
    let bar = player_bar(t, slider)?;
    descendant_with(t, &bar, telegram::CLOSE)
}

/// The speed button of the player bar that holds `slider`.
pub(crate) fn telegram_speed_button<T: Tree>(t: &T, slider: &T::El) -> Option<T::El> {
    let bar = player_bar(t, slider)?;
    t.descendants(&bar)
        .into_iter()
        .find(|d| t.control_type(d) == Some(BUTTON) && has_class(t, d, telegram::SPEED_BUTTON))
}

/// The open speed menu's items under `document`, in [`TELEGRAM_SPEEDS`] order: the
/// `RadioButton` children of the one `Menu` of class `playback-rate-menu`, and only when there
/// are as many as speeds (any other menu is not trusted).
pub(crate) fn telegram_speed_items<T: Tree>(t: &T, document: &T::El) -> Option<Vec<T::El>> {
    let mut menus = t
        .find_all(document, MENU)
        .into_iter()
        .filter(|m| has_class(t, m, telegram::SPEED_MENU));
    let menu = menus.next()?;
    if menus.next().is_some() {
        return None;
    }
    let items: Vec<_> = t
        .children(&menu)
        .into_iter()
        .filter(|i| t.control_type(i) == Some(RADIO_BUTTON))
        .collect();
    (items.len() == TELEGRAM_SPEEDS.len()).then_some(items)
}

/// Which speed the menu shows selected, as an index into [`TELEGRAM_SPEEDS`], from each item's
/// selection state: exactly one selected, every state read, and one per speed; else unknown.
pub(crate) fn telegram_speed_of(selected: &[Option<bool>]) -> Option<usize> {
    if selected.len() != TELEGRAM_SPEEDS.len() || selected.iter().any(Option::is_none) {
        return None;
    }
    let mut on = (0..selected.len()).filter(|&i| selected[i] == Some(true));
    let first = on.next()?;
    on.next().is_none().then_some(first)
}

/// What is under (x, y) on `site`. `exe_listens` is whether the app can listen to the browser
/// (see [`listens_in`]); a sound sticker in one it can't is [`Miss::NoListen`].
pub(crate) fn find_target<T: Tree>(
    t: &T,
    x: i32,
    y: i32,
    site: Site,
    exe_listens: bool,
) -> Result<Target<T::El>, Miss> {
    match site {
        Site::WhatsApp => {
            let (row, document) = find_row(t, x, y)?;
            match voice_note(t, &row, &document) {
                Some(note) => Ok(Target::VoiceNote(note)),
                None => media_row(t, &row, &document, exe_listens),
            }
        }
        Site::Instagram => instagram_player(t, x, y).map(Target::Player),
        Site::Telegram => telegram_item(t, x, y).map(Target::Telegram),
    }
}

fn named_in<T: Tree>(t: &T, e: &T::El, labels: &[&str]) -> bool {
    t.name(e).is_some_and(|n| labels.contains(&n.as_str()))
}

/// Opens the note's message menu and invokes its Download item. `wait` is called between polls
/// for the menu: it sleeps a little and returns false once the menu's time budget is gone.
/// `menu_found` is called once the Download item is found, before it is invoked.
pub(crate) fn save_note<T: Tree>(
    t: &T,
    note: &Note<T::El>,
    menu_found: impl FnOnce(),
    mut wait: impl FnMut() -> bool,
) -> Result<(), Miss> {
    // No fallback by position: the same menu holds the reactions.
    let options = t
        .find_all(&note.row, BUTTON)
        .into_iter()
        .find(|b| named_in(t, b, &OPTIONS_LABELS))
        .ok_or(Miss::CouldNotSave)?;
    if !t.invoke(&options) {
        return Err(Miss::CouldNotSave);
    }

    // Poll, wait, and poll once more after the last wait: the menu may open during it.
    let mut last = false;
    loop {
        let download = t
            .find_all(&note.document, MENU_ITEM)
            .into_iter()
            .find(|m| named_in(t, m, &DOWNLOAD_LABELS));
        if let Some(download) = download {
            menu_found();
            if t.invoke(&download) {
                return Ok(());
            }
            break;
        }
        if last {
            break;
        }
        last = !wait();
    }
    // Close the menu again.
    t.invoke(&options);
    Err(Miss::CouldNotSave)
}

/// A [`Tree`] that is empty past a cutoff: no call reaches the app any more, and nothing is
/// invoked. Records when the first invoke (the options button) happened.
struct Timed<'a, T, C> {
    tree: &'a T,
    now: C,
    cutoff: Cell<Instant>,
    first_invoke: Cell<Option<Instant>>,
    /// When the element under the pointer came back (the first `at` that reached the app).
    pointed: Cell<Option<Instant>>,
}

impl<T: Tree, C: Fn() -> Instant> Timed<'_, T, C> {
    fn open(&self) -> bool {
        (self.now)() < self.cutoff.get()
    }
}

impl<T: Tree, C: Fn() -> Instant> Tree for Timed<'_, T, C> {
    type El = T::El;

    fn at(&self, x: i32, y: i32) -> Option<T::El> {
        if !self.open() {
            return None;
        }
        let hit = self.tree.at(x, y);
        if self.pointed.get().is_none() {
            self.pointed.set(Some((self.now)()));
        }
        hit
    }
    fn control_type(&self, e: &T::El) -> Option<i32> {
        self.open().then(|| self.tree.control_type(e)).flatten()
    }
    fn name(&self, e: &T::El) -> Option<String> {
        self.open().then(|| self.tree.name(e)).flatten()
    }
    fn rect(&self, e: &T::El) -> Option<Rect> {
        self.open().then(|| self.tree.rect(e)).flatten()
    }
    fn parent(&self, e: &T::El) -> Option<T::El> {
        self.open().then(|| self.tree.parent(e)).flatten()
    }
    fn find_all(&self, root: &T::El, control_type: i32) -> Vec<T::El> {
        if self.open() {
            self.tree.find_all(root, control_type)
        } else {
            Vec::new()
        }
    }
    fn children(&self, e: &T::El) -> Vec<T::El> {
        if self.open() {
            self.tree.children(e)
        } else {
            Vec::new()
        }
    }
    fn child_buttons(&self, e: &T::El) -> Vec<T::El> {
        if self.open() {
            self.tree.child_buttons(e)
        } else {
            Vec::new()
        }
    }
    fn value(&self, e: &T::El) -> Option<String> {
        self.open().then(|| self.tree.value(e)).flatten()
    }
    fn class_name(&self, e: &T::El) -> Option<String> {
        self.open().then(|| self.tree.class_name(e)).flatten()
    }
    fn descendants(&self, e: &T::El) -> Vec<T::El> {
        if self.open() {
            self.tree.descendants(e)
        } else {
            Vec::new()
        }
    }
    fn range(&self, e: &T::El) -> Option<(f64, f64)> {
        self.open().then(|| self.tree.range(e)).flatten()
    }
    fn invoke(&self, e: &T::El) -> bool {
        if !self.open() || !self.tree.invoke(e) {
            return false;
        }
        if self.first_invoke.get().is_none() {
            self.first_invoke.set(Some((self.now)()));
        }
        true
    }
}

/// A voice note found and saved: what the claim needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Saved {
    pub length_secs: Option<u32>,
    pub bubble: Rect,
}

/// What a pick that saved a file or found something to listen to hands back.
pub(crate) enum Outcome<E> {
    /// A voice note or a video, saved through WhatsApp's Download item.
    Saved { saved: Saved, kind: Kind },
    /// A sticker or Instagram's player: nothing is saved or invoked, the target and its
    /// elements go to the worker that found them, which lives on the same thread.
    Listen(Target<E>),
}

/// What the pick's worker answers: a voice note or a video saved (its kind, and when its
/// Download was invoked), or a sticker or Instagram's player it now listens to as card item
/// `card_id`. A listen opens no claim: it has no file to wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    Saved(Saved, Kind, SystemTime),
    Listening { card_id: u64 },
}

/// What a pick hands the claim: whether it saved a voice note or a video, its length, where
/// its bubble and WhatsApp's window are (physical px), and when Download was invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Picked {
    pub kind: Kind,
    pub length_secs: Option<u32>,
    pub bubble: Rect,
    pub window: Rect,
    pub invoked: SystemTime,
}

/// The whole pick for a press at `pressed`: finds what is under (x, y) within [`FIND_BUDGET`]
/// (a tree with nothing to act on there is [`Miss::NotANote`], an album [`Miss::Album`]; one
/// that ran out of the budget is [`Miss::Slow`]; nothing is invoked either way). A voice note
/// or a video is then saved, giving the menu [`MENU_BUDGET`] from the options invoke and
/// looking every 50 ms; a sticker or a player comes back unsaved as [`Outcome::Listen`]. Past
/// [`ABANDON_AFTER`] the tree reads as empty and nothing more is invoked: a save that fails
/// after that is [`Miss::Slow`], not [`Miss::CouldNotSave`]. `now` is the clock and `sleep`
/// waits on it. The [`Stages`] come back with the result, whatever it is.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_and_save<T: Tree>(
    tree: &T,
    x: i32,
    y: i32,
    site: Site,
    exe_listens: bool,
    pressed: Instant,
    now: impl Fn() -> Instant,
    mut sleep: impl FnMut(Duration),
) -> (Result<Outcome<T::El>, Miss>, Stages) {
    let timed = Timed {
        tree,
        now,
        cutoff: Cell::new(pressed + FIND_BUDGET),
        first_invoke: Cell::new(None),
        pointed: Cell::new(None),
    };
    let since_press = |at: Instant| at.saturating_duration_since(pressed).as_millis();
    let mut stages = Stages::default();
    let found = find_target(&timed, x, y, site, exe_listens);
    stages.point = timed.pointed.get().map(since_press);
    let target = match found {
        Ok(target) => target,
        // Past the find budget the tree reads as empty: "no note" is then the cutoff's
        // doing, not the chat's, so it must not tell the user to point elsewhere.
        Err(_) if !timed.open() => return (Err(Miss::Slow), stages),
        Err(miss) => return (Err(miss), stages),
    };
    stages.found = Some(since_press((timed.now)()));
    if !timed.open() {
        // The last read ran over: too late to act on it.
        return (Err(Miss::Slow), stages);
    }
    let (note, kind) = match target {
        Target::VoiceNote(note) => (note, Kind::VoiceNote),
        Target::Video(note) => (note, Kind::Video),
        listen @ (Target::Sticker(_) | Target::Player(_) | Target::Telegram(_)) => {
            return (Ok(Outcome::Listen(listen)), stages);
        }
    };
    timed.cutoff.set(pressed + ABANDON_AFTER);
    let menu_left = || {
        timed
            .first_invoke
            .get()
            .and_then(|at| MENU_BUDGET.checked_sub((timed.now)().saturating_duration_since(at)))
            .filter(|left| !left.is_zero())
    };
    let wait = || {
        if menu_left().is_none() {
            return false;
        }
        sleep(MENU_POLL);
        menu_left().is_some()
    };
    let saved = save_note(
        &timed,
        &note,
        || stages.menu = Some(since_press((timed.now)())),
        wait,
    );
    match saved {
        Ok(()) => {
            stages.download = Some(since_press((timed.now)()));
            let saved = Saved {
                length_secs: note.length_secs,
                bubble: note.bubble,
            };
            (Ok(Outcome::Saved { saved, kind }), stages)
        }
        // Cut off by the abandon time: the browser was slow, not missing a Download item.
        Err(_) if !timed.open() => (Err(Miss::Slow), stages),
        Err(miss) => (Err(miss), stages),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// What Chrome names a chat row: its sender, message and time.
    const ROW_NAME: &str = "Ana: nota de voz 1:34, 10:42";

    struct Node {
        control_type: i32,
        name: Option<String>,
        rect: Option<Rect>,
        value: Option<String>,
        range: Option<(f64, f64)>,
        parent: Option<usize>,
        /// Only visible once the options button was invoked.
        in_menu: bool,
        /// The HTML class, as Chrome gives it.
        class: Option<String>,
    }

    /// A tree of nodes by index. Invoking an options button opens "the menu": nodes flagged
    /// `in_menu` only show up in `find_all` from then on, and invoking it again closes it.
    struct FakeTree {
        nodes: RefCell<Vec<Node>>,
        hit: Cell<Option<usize>>,
        menu_open: Cell<bool>,
        /// (control type, name) of every invoked element, in order.
        invoked: RefCell<Vec<(i32, String)>>,
        /// The menu opens only when the test says so, not when the options button is invoked.
        menu_manual: Cell<bool>,
        /// Names whose invoke fails.
        failing: RefCell<Vec<String>>,
        /// Every element whose name was fetched, by `name` or by a labelled call (`find_all`
        /// for buttons and menu items, `child_buttons`): what the real tree would copy into
        /// this process.
        fetched: RefCell<Vec<usize>>,
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    impl FakeTree {
        fn new() -> Self {
            FakeTree {
                nodes: RefCell::new(Vec::new()),
                hit: Cell::new(None),
                menu_open: Cell::new(false),
                invoked: RefCell::new(Vec::new()),
                menu_manual: Cell::new(false),
                failing: RefCell::new(Vec::new()),
                fetched: RefCell::new(Vec::new()),
            }
        }

        fn add(&self, control_type: i32, name: &str, parent: Option<usize>) -> usize {
            let mut nodes = self.nodes.borrow_mut();
            nodes.push(Node {
                control_type,
                name: (!name.is_empty()).then(|| name.to_string()),
                rect: None,
                value: None,
                range: None,
                parent,
                in_menu: false,
                class: None,
            });
            nodes.len() - 1
        }

        fn with_class(&self, i: usize, class: &str) -> usize {
            self.nodes.borrow_mut()[i].class = Some(class.to_string());
            i
        }

        /// A node of `control_type` named `name`, of class `class`, under `parent`.
        fn classed(&self, control_type: i32, name: &str, class: &str, parent: usize) -> usize {
            let i = self.add(control_type, name, Some(parent));
            self.with_class(i, class)
        }

        fn with_rect(&self, i: usize, r: Rect) -> usize {
            self.nodes.borrow_mut()[i].rect = Some(r);
            i
        }

        fn with_value(&self, i: usize, v: &str) -> usize {
            self.nodes.borrow_mut()[i].value = Some(v.to_string());
            i
        }

        fn with_range(&self, i: usize, value: f64, max: f64) -> usize {
            self.nodes.borrow_mut()[i].range = Some((value, max));
            i
        }

        fn fetched(&self) -> Vec<usize> {
            let mut fetched = self.fetched.borrow().clone();
            fetched.sort_unstable();
            fetched.dedup();
            fetched
        }

        fn menu_item(&self, name: &str, document: usize) {
            let i = self.add(MENU_ITEM, name, Some(document));
            self.nodes.borrow_mut()[i].in_menu = true;
        }

        fn is_under(&self, mut i: usize, root: usize) -> bool {
            loop {
                let Some(p) = self.nodes.borrow()[i].parent else {
                    return false;
                };
                if p == root {
                    return true;
                }
                i = p;
            }
        }

        fn invoked(&self) -> Vec<String> {
            self.invoked
                .borrow()
                .iter()
                .map(|(_, n)| n.clone())
                .collect()
        }

        fn invoked_typed(&self) -> Vec<(i32, String)> {
            self.invoked.borrow().clone()
        }

        /// A chat row with media: document > row > bubble > one button per entry, each with a
        /// picture of the given size inside it, plus WhatsApp's options button and its menu.
        /// Returns (document, row, bubble, the media buttons in order).
        fn media_chat(
            &self,
            media: &[(&str, Option<(i32, i32)>)],
        ) -> (usize, usize, usize, Vec<usize>) {
            let doc = self.add(DOCUMENT, "WhatsApp", None);
            let row = self.add(DATA_ITEM, ROW_NAME, Some(doc));
            self.with_rect(row, rect(0, 100, 1000, 500));
            let bubble = self.add(GROUP, "", Some(row));
            self.with_rect(bubble, rect(40, 105, 700, 495));
            let mut buttons = Vec::new();
            for (name, picture) in media {
                let button = self.add(BUTTON, name, Some(bubble));
                match picture {
                    Some((w, h)) => {
                        self.with_rect(button, rect(50, 110, 50 + w, 110 + h));
                        let image = self.add(IMAGE, "", Some(button));
                        self.with_rect(image, rect(50, 110, 50 + w, 110 + h));
                    }
                    None => {
                        self.with_rect(button, rect(60, 120, 100, 140));
                    }
                }
                buttons.push(button);
            }
            let group = self.add(GROUP, "Acciones de mensajes", Some(row));
            self.add(BUTTON, "Abrir opciones del mensaje", Some(group));
            self.menu_item("Descargar", doc);
            (doc, row, bubble, buttons)
        }

        fn name_of(&self, i: usize) -> String {
            self.nodes.borrow()[i].name.clone().unwrap_or_default()
        }

        /// Instagram's chat, as far as the pick cares: a chat list whose rows and a
        /// conversation whose messages are buttons named with their text, and among the
        /// messages the player (`buttons` are its button children, in order) with its slider.
        fn instagram_chat(&self, buttons: &[&str]) -> Instagram {
            let root = self.add(DOCUMENT, "Instagram", None);
            let list = self.add(GROUP, "", Some(root));
            let mut texts = Vec::new();
            for text in ["Ana: la clave del wifi es 1234", "Beto: nos vemos mañana"] {
                texts.push(self.add(BUTTON, text, Some(list)));
            }
            let conversation = self.add(GROUP, "", Some(root));
            let messages = self.add(GROUP, "", Some(conversation));
            texts.push(self.add(BUTTON, "Tú: mi número es 600 000 000", Some(messages)));
            let player = self.add(GROUP, "", Some(messages));
            self.with_rect(player, rect(300, 200, 600, 260));
            let slider = self.add(SLIDER, "", Some(player));
            self.with_range(slider, 3.0, 28.5);
            let buttons = buttons
                .iter()
                .map(|b| self.add(BUTTON, b, Some(player)))
                .collect();
            texts.push(self.add(BUTTON, "Ana: ya llegué a casa", Some(messages)));
            Instagram {
                messages,
                player,
                slider,
                buttons,
                texts,
            }
        }

        /// Another player among `chat`'s messages: its slider at `max` seconds, its buttons
        /// named `buttons`. Returns (player, slider, buttons).
        fn another_player(
            &self,
            chat: &Instagram,
            buttons: &[&str],
            max: f64,
            r: Rect,
        ) -> (usize, usize, Vec<usize>) {
            let player = self.add(GROUP, "", Some(chat.messages));
            self.with_rect(player, r);
            let slider = self.add(SLIDER, "", Some(player));
            self.with_range(slider, 0.0, max);
            let buttons = buttons
                .iter()
                .map(|b| self.add(BUTTON, b, Some(player)))
                .collect();
            (player, slider, buttons)
        }

        /// A chat: document > row (DataItem) > bubble > slider "0:00/1:34", with a hover group
        /// holding the options button, and Download in the menu. Returns (document, row).
        fn voice_chat(&self, options: &str, download: &str) -> (usize, usize) {
            self.voice_chat_menu(
                options,
                &["Responder", "Copiar selección", download, "Eliminar"],
            )
        }

        /// [`Self::voice_chat`] with the menu's items, in order. The document and the row are
        /// named as Chrome names them (the row by its contents); reading either name panics.
        fn voice_chat_menu(&self, options: &str, menu: &[&str]) -> (usize, usize) {
            let doc = self.add(DOCUMENT, "WhatsApp", None);
            let row = self.add(DATA_ITEM, ROW_NAME, Some(doc));
            self.with_rect(row, rect(0, 100, 500, 200));
            let bubble = self.add(GROUP, "", Some(row));
            self.with_rect(bubble, rect(50, 110, 300, 190));
            let slider = self.add(
                SLIDER,
                "Barra deslizante de progreso de nota de voz",
                Some(bubble),
            );
            self.with_value(slider, "0:00/1:34");
            self.add(BUTTON, "Reproducir mensaje de voz", Some(bubble));
            let group = self.add(GROUP, "Acciones de mensajes", Some(row));
            self.add(BUTTON, "Responder al mensaje", Some(group));
            self.add(BUTTON, options, Some(group));
            for label in menu {
                self.menu_item(label, doc);
            }
            (doc, row)
        }
    }

    /// The parts of [`FakeTree::instagram_chat`].
    struct Instagram {
        /// The conversation's message list, the player's parent.
        messages: usize,
        player: usize,
        slider: usize,
        /// The player's button children, in order.
        buttons: Vec<usize>,
        /// Every message and chat button, named with its text.
        texts: Vec<usize>,
    }

    impl Tree for FakeTree {
        type El = usize;

        fn at(&self, _x: i32, _y: i32) -> Option<usize> {
            self.hit.get()
        }
        fn control_type(&self, e: &usize) -> Option<i32> {
            Some(self.nodes.borrow()[*e].control_type)
        }
        /// Panics for anything but a button or menu item: every test that runs a pick through
        /// this tree checks that the pick never reads a row's name, which is its message.
        fn name(&self, e: &usize) -> Option<String> {
            let nodes = self.nodes.borrow();
            let node = &nodes[*e];
            assert!(
                is_labelled(node.control_type),
                "the pick read the name of a control of type {}, not a button or menu item",
                node.control_type
            );
            self.fetched.borrow_mut().push(*e);
            node.name.clone()
        }
        fn rect(&self, e: &usize) -> Option<Rect> {
            self.nodes.borrow()[*e].rect
        }
        fn parent(&self, e: &usize) -> Option<usize> {
            self.nodes.borrow()[*e].parent
        }
        fn find_all(&self, root: &usize, control_type: i32) -> Vec<usize> {
            let count = self.nodes.borrow().len();
            let found: Vec<usize> = (0..count)
                .filter(|&i| {
                    let nodes = self.nodes.borrow();
                    let n = &nodes[i];
                    n.control_type == control_type && (!n.in_menu || self.menu_open.get())
                })
                .filter(|&i| self.is_under(i, *root))
                .collect();
            if is_labelled(control_type) {
                self.fetched.borrow_mut().extend(&found);
            }
            found
        }
        /// Types and rectangles only: the real tree's plain request.
        fn children(&self, e: &usize) -> Vec<usize> {
            let count = self.nodes.borrow().len();
            (0..count)
                .filter(|&i| {
                    let nodes = self.nodes.borrow();
                    nodes[i].parent == Some(*e) && (!nodes[i].in_menu || self.menu_open.get())
                })
                .collect()
        }
        fn child_buttons(&self, e: &usize) -> Vec<usize> {
            let buttons: Vec<usize> = self
                .children(e)
                .into_iter()
                .filter(|&i| self.nodes.borrow()[i].control_type == BUTTON)
                .collect();
            self.fetched.borrow_mut().extend(&buttons);
            buttons
        }
        fn range(&self, e: &usize) -> Option<(f64, f64)> {
            self.nodes.borrow()[*e].range
        }
        fn value(&self, e: &usize) -> Option<String> {
            self.nodes.borrow()[*e].value.clone()
        }
        fn class_name(&self, e: &usize) -> Option<String> {
            self.nodes.borrow()[*e].class.clone()
        }
        /// Types, rectangles and classes only, as `children`.
        fn descendants(&self, e: &usize) -> Vec<usize> {
            let count = self.nodes.borrow().len();
            (0..count)
                .filter(|&i| self.is_under(i, *e))
                .filter(|&i| !self.nodes.borrow()[i].in_menu || self.menu_open.get())
                .collect()
        }
        fn invoke(&self, e: &usize) -> bool {
            let (control_type, name) = {
                let nodes = self.nodes.borrow();
                (
                    nodes[*e].control_type,
                    nodes[*e].name.clone().unwrap_or_default(),
                )
            };
            self.invoked.borrow_mut().push((control_type, name.clone()));
            if self.failing.borrow().contains(&name) {
                return false;
            }
            if OPTIONS_LABELS.contains(&name.as_str()) && !self.menu_manual.get() {
                self.menu_open.set(!self.menu_open.get());
            }
            true
        }
    }

    /// What Telegram Web names a text message's text: what the user wrote.
    const TG_TEXT: &str = "Ana: la clave del wifi es 1234";

    /// The parts of [`FakeTree::telegram_chat`].
    struct Telegram {
        doc: usize,
        chat: usize,
        text: usize,
        round: usize,
        round_canvas: usize,
        round_time: usize,
        round_transcribe: usize,
        voice: usize,
        voice_toggle: usize,
        voice_icon: usize,
        voice_waveform: usize,
        voice_length: usize,
        voice_transcribe: usize,
        voice_transcript: usize,
        photo: usize,
        photo_button: usize,
        sticker: usize,
    }

    impl FakeTree {
        /// Telegram Web K's chat as the probe saw it (2026-12-14): the document, the chat list
        /// with a chat named with its last message, and the messages, each a `Group` of class
        /// `bubble`: a text, a round video, a voice message, a photo and a sticker. Every text
        /// and label carries a name, so a pick that read one would fetch it.
        fn telegram_chat(&self) -> Telegram {
            let doc = self.add(DOCUMENT, "Telegram Web", None);
            self.with_rect(doc, rect(0, 0, 1700, 1000));
            let list = self.classed(GROUP, "", "chatlist-container sidebar", doc);
            self.classed(50005, TG_TEXT, "row chatlist-chat", list);
            let chat = self.classed(GROUP, "", "bubbles has-groups", doc);

            let text = self.classed(GROUP, "", "bubble is-in can-have-tail", chat);
            self.with_rect(text, rect(700, 100, 1400, 150));
            self.classed(50020, TG_TEXT, "", text);

            let round = self.classed(
                GROUP,
                "",
                "bubble hide-name round is-message-empty just-media is-in with-beside-button",
                chat,
            );
            self.with_rect(round, rect(700, 200, 1400, 480));
            let media = self.classed(
                BUTTON,
                "Open media",
                "attachment media-container no-background",
                round,
            );
            self.with_rect(media, rect(740, 200, 1020, 480));
            let round_canvas = self.classed(IMAGE, "", "video-round-canvas", media);
            self.with_rect(round_canvas, rect(740, 200, 1020, 480));
            self.classed(IMAGE, "", "progress-ring", media);
            let time = self.classed(GROUP, "", "time-inner", round);
            let round_time = self.classed(50020, "03:46", "", time);
            let round_transcribe = self.classed(
                BUTTON,
                "Transcribe audio",
                "bubble-beside-button bubble-beside-button--transcribe with-hover",
                round,
            );

            // A voice message as the probe saw it: Telegram's own `audio-element` is not in
            // the tree, so its parts are the bubble's direct children.
            let voice = self.classed(
                GROUP,
                "",
                "bubble voice-message min-content is-single-document hide-name is-out \
                 can-have-tail is-group-first is-group-last is-sent",
                chat,
            );
            self.with_rect(voice, rect(700, 500, 1400, 560));
            let voice_transcribe =
                self.classed(GROUP, "Transcribe audio", "audio-to-text-button", voice);
            let voice_waveform = self.classed(IMAGE, "", "audio-waveform-bars", voice);
            self.classed(IMAGE, "", "audio-waveform-bars", voice);
            let voice_length = self.classed(50020, "0:16", "", voice);
            let voice_toggle =
                self.classed(GROUP, "Play", "audio-toggle row-media row-media-big", voice);
            let voice_icon = self.classed(IMAGE, "", "audio-animated-icon", voice_toggle);
            let voice_time = self.classed(GROUP, "", "time-inner", voice);
            self.classed(50020, "09:56", "", voice_time);
            let voice_transcript =
                self.classed(GROUP, "", "audio-transcribed-text is-error", voice);
            self.classed(50020, TG_TEXT, "", voice_transcript);

            let photo = self.classed(
                GROUP,
                "",
                "bubble hide-name photo has-plain-media-tail is-in",
                chat,
            );
            self.with_rect(photo, rect(700, 600, 1400, 900));
            let photo_button = self.classed(
                BUTTON,
                "Open media",
                "attachment media-container no-background",
                photo,
            );

            let sticker = self.classed(GROUP, "", "bubble sticker just-media is-in", chat);
            self.with_rect(sticker, rect(700, 920, 1400, 990));
            self.classed(
                BUTTON,
                "Open media",
                "attachment media-sticker-wrapper",
                sticker,
            );

            Telegram {
                doc,
                chat,
                text,
                round,
                round_canvas,
                round_time,
                round_transcribe,
                voice,
                voice_toggle,
                voice_icon,
                voice_waveform,
                voice_length,
                voice_transcribe,
                voice_transcript,
                photo,
                photo_button,
                sticker,
            }
        }

        /// Telegram's player bar at the top of the chat, as it shows once a message plays.
        /// Returns (the bar, its slider, its Close button).
        fn telegram_player_bar(&self, doc: usize, value: f64, max: f64) -> (usize, usize, usize) {
            let bar = self.classed(GROUP, "", "pinned-container pinned-audio is-visible", doc);
            self.classed(BUTTON, "Previous media", "btn-icon", bar);
            self.classed(BUTTON, "Pause", "btn-icon pinned-audio-ico", bar);
            self.classed(BUTTON, "Next media", "btn-icon", bar);
            let content = self.classed(GROUP, "", "pinned-container-content", bar);
            self.classed(50020, "Ana", "", content);
            self.classed(BUTTON, "Playback speed", "btn-icon btn-menu-toggle", bar);
            let close = self.classed(
                BUTTON,
                "Close",
                "btn-icon close pinned-container-close pinned-audio-close",
                bar,
            );
            let progress = self.classed(
                GROUP,
                "",
                "progress-line use-transform pinned-audio-progress",
                bar,
            );
            let slider = self.classed(SLIDER, "Playback position", "progress-line__seek", progress);
            self.with_range(slider, value, max);
            (bar, slider, close)
        }
    }

    /// The Telegram item under the hit; anything else fails the test.
    fn telegram_found(t: &FakeTree) -> TelegramItem<usize> {
        match find_target(t, 0, 0, Site::Telegram, true) {
            Ok(Target::Telegram(item)) => item,
            Ok(_) => panic!("not a Telegram item"),
            Err(miss) => panic!("nothing found: {miss:?}"),
        }
    }

    fn telegram_miss(t: &FakeTree) -> Miss {
        match find_target(t, 0, 0, Site::Telegram, true) {
            Ok(_) => panic!("found something"),
            Err(miss) => miss,
        }
    }

    #[test]
    fn telegram_is_a_chromium_browser_titled_telegram() {
        assert_eq!(site_of("chrome.exe", "Telegram Web"), Some(Site::Telegram));
        assert_eq!(
            site_of("msedge.exe", "(3) Telegram Web"),
            Some(Site::Telegram)
        );
        assert_eq!(site_of("Brave.exe", "telegram web"), Some(Site::Telegram));
        // The app can't listen to Firefox, and Telegram's own app has no web tree.
        assert_eq!(site_of("firefox.exe", "Telegram Web"), None);
        assert_eq!(site_of("Telegram.exe", "Telegram"), None);
        assert_eq!(site_of("chrome.exe", "Google"), None);
        // The other sites keep their place.
        assert_eq!(site_of("chrome.exe", "WhatsApp"), Some(Site::WhatsApp));
        assert_eq!(site_of("chrome.exe", "Instagram"), Some(Site::Instagram));
    }

    #[test]
    fn telegram_round_is_found_from_its_picture() {
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        t.hit.set(Some(tg.round_canvas));
        let item = telegram_found(&t);
        assert_eq!(item.press, tg.round_canvas);
        assert_eq!(item.kind, Kind::Video);
        assert_eq!(item.document, tg.doc);
        assert_eq!(item.bubble, rect(700, 200, 1400, 480));
        assert_eq!(item.area, Some(rect(740, 200, 1020, 480)));
        assert!(t.fetched().is_empty(), "a name was read");
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn telegram_round_is_found_from_anywhere_in_its_bubble() {
        for hit in ["time", "transcribe", "bubble"] {
            let t = FakeTree::new();
            let tg = t.telegram_chat();
            t.hit.set(Some(match hit {
                "time" => tg.round_time,
                "transcribe" => tg.round_transcribe,
                _ => tg.round,
            }));
            let item = telegram_found(&t);
            // Never Telegram's "Transcribe audio", even when the pointer is on it.
            assert_eq!(item.press, tg.round_canvas, "from {hit}");
            assert_eq!(item.kind, Kind::Video);
            assert!(t.fetched().is_empty(), "a name was read from {hit}");
        }
    }

    #[test]
    fn telegram_voice_message_plays_through_its_toggle() {
        for hit in [
            "waveform",
            "toggle",
            "icon",
            "length",
            "transcribe",
            "transcript",
            "bubble",
        ] {
            let t = FakeTree::new();
            let tg = t.telegram_chat();
            t.hit.set(Some(match hit {
                "waveform" => tg.voice_waveform,
                "toggle" => tg.voice_toggle,
                "icon" => tg.voice_icon,
                "length" => tg.voice_length,
                "transcribe" => tg.voice_transcribe,
                "transcript" => tg.voice_transcript,
                _ => tg.voice,
            }));
            let item = telegram_found(&t);
            assert_eq!(item.press, tg.voice_toggle, "from {hit}");
            assert_eq!(item.kind, Kind::VoiceMessage);
            assert_eq!(item.bubble, rect(700, 500, 1400, 560));
            assert_eq!(item.area, None);
            assert!(t.fetched().is_empty(), "a name was read from {hit}");
        }
    }

    #[test]
    fn telegram_round_with_an_audio_toggle_is_still_the_round() {
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        t.classed(GROUP, "", "audio-toggle", tg.round);
        t.hit.set(Some(tg.round_canvas));
        let item = telegram_found(&t);
        assert_eq!(item.press, tg.round_canvas);
        assert_eq!(item.kind, Kind::Video);
    }

    #[test]
    fn telegram_text_photo_and_sticker_are_nothing_to_transcribe() {
        for hit in [
            "text",
            "photo",
            "photo button",
            "sticker",
            "chat",
            "document",
        ] {
            let t = FakeTree::new();
            let tg = t.telegram_chat();
            t.hit.set(Some(match hit {
                "text" => tg.text,
                "photo" => tg.photo,
                "photo button" => tg.photo_button,
                "sticker" => tg.sticker,
                "chat" => tg.chat,
                _ => tg.doc,
            }));
            assert_eq!(telegram_miss(&t), Miss::NotANote, "on {hit}");
            assert!(t.fetched().is_empty(), "a name was read on {hit}");
            assert!(t.invoked().is_empty());
        }
    }

    #[test]
    fn telegram_without_class_names_finds_nothing() {
        // Telegram Web A, or a tree that gives no classes: nothing is guessed.
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "Telegram Web", None);
        let bubble = t.add(GROUP, "", Some(doc));
        t.with_rect(bubble, rect(0, 0, 10, 10));
        let button = t.add(BUTTON, "Open media", Some(bubble));
        t.add(IMAGE, "", Some(button));
        t.hit.set(Some(button));
        assert_eq!(telegram_miss(&t), Miss::NotANote);
        assert!(t.fetched().is_empty());
    }

    #[test]
    fn telegram_round_without_its_canvas_or_voice_without_toggle_is_nothing() {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "Telegram Web", None);
        let round = t.classed(GROUP, "", "bubble round", doc);
        t.with_rect(round, rect(0, 0, 10, 10));
        let media = t.classed(BUTTON, "Open media", "attachment media-container", round);
        t.hit.set(Some(media));
        assert_eq!(telegram_miss(&t), Miss::NotANote);

        let voice = t.classed(GROUP, "", "bubble voice-message", doc);
        t.with_rect(voice, rect(0, 20, 10, 30));
        let waveform = t.classed(IMAGE, "", "audio-waveform-bars", voice);
        t.hit.set(Some(waveform));
        assert_eq!(telegram_miss(&t), Miss::NotANote);

        // A toggle in a bubble that isn't a voice message (a music file) is not one either.
        let music = t.classed(GROUP, "", "bubble is-single-document", doc);
        t.with_rect(music, rect(0, 40, 10, 50));
        let toggle = t.classed(GROUP, "", "audio-toggle", music);
        t.hit.set(Some(toggle));
        assert_eq!(telegram_miss(&t), Miss::NotANote);
    }

    #[test]
    fn telegram_class_tokens_match_whole_words() {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "Telegram Web", None);
        // "bubbles" and "bubble-beside-button" are not "bubble"; "rounded" is not "round".
        let chat = t.classed(GROUP, "", "bubbles", doc);
        let wrapper = t.classed(GROUP, "", "bubble-beside-button rounded", chat);
        t.with_rect(wrapper, rect(0, 0, 10, 10));
        let canvas = t.classed(IMAGE, "", "video-round-canvas", wrapper);
        t.hit.set(Some(canvas));
        assert_eq!(telegram_miss(&t), Miss::NotANote);
    }

    #[test]
    fn telegram_walk_up_is_bounded() {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "Telegram Web", None);
        let bubble = t.classed(GROUP, "", "bubble round", doc);
        t.with_rect(bubble, rect(0, 0, 10, 10));
        t.classed(IMAGE, "", "video-round-canvas", bubble);
        let mut at = bubble;
        for _ in 0..=MAX_PARENTS {
            at = t.add(GROUP, "", Some(at));
        }
        t.hit.set(Some(at));
        assert_eq!(telegram_miss(&t), Miss::NotANote);
    }

    #[test]
    fn telegram_pick_listens_and_invokes_nothing() {
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        t.hit.set(Some(tg.round_canvas));
        let start = Instant::now();
        let (result, stages) =
            find_and_save(&t, 0, 0, Site::Telegram, true, start, || start, |_| {});
        match result {
            Ok(Outcome::Listen(Target::Telegram(item))) => assert_eq!(item.press, tg.round_canvas),
            Ok(_) => panic!("not a Telegram listen"),
            Err(miss) => panic!("missed: {miss:?}"),
        }
        assert!(stages.found.is_some());
        assert!(t.invoked().is_empty());
        assert!(t.fetched().is_empty());
    }

    #[test]
    fn telegram_player_bar_slider_and_close() {
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        // Before anything plays there is no bar, and the chat's other sliders are not its own.
        let viewer = t.classed(GROUP, "", "media-viewer-controls", tg.doc);
        let other = t.classed(SLIDER, "", "progress-line__seek", viewer);
        t.with_range(other, 1.0, 9.0);
        assert_eq!(telegram_slider(&t, &tg.doc), None);
        assert_eq!(telegram_close(&t, &other), None);

        let (_, slider, close) = t.telegram_player_bar(tg.doc, 0.62, 6.61);
        assert_eq!(telegram_slider(&t, &tg.doc), Some(slider));
        assert_eq!(t.range(&slider), Some((0.62, 6.61)));
        assert_eq!(telegram_close(&t, &slider), Some(close));
        assert!(t.fetched().is_empty(), "a name was read");
    }

    /// Telegram's open speed menu as the probe saw it: a `Menu` under the document whose four
    /// `RadioButton` items are 0.5x, 1x, 1.5x and 2x. Returns the items.
    fn telegram_speed_menu(t: &FakeTree, doc: usize) -> Vec<usize> {
        t.classed(GROUP, "", "btn-menu-overlay", doc);
        let menu = t.classed(
            MENU,
            "",
            "btn-menu bottom-left playback-rate-menu active",
            doc,
        );
        ["0.5x", "1x", "1.5x", "2x"]
            .iter()
            .map(|label| t.classed(RADIO_BUTTON, label, "btn-menu-item rp-overflow", menu))
            .collect()
    }

    #[test]
    fn telegram_speed_button_and_menu_items() {
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        let (bar, slider, _) = t.telegram_player_bar(tg.doc, 0.62, 6.61);
        let button = t
            .children(&bar)
            .into_iter()
            .find(|b| t.class_name(b).as_deref() == Some("btn-icon btn-menu-toggle"))
            .unwrap();
        assert_eq!(telegram_speed_button(&t, &slider), Some(button));
        // Closed, no items; open, its four in order.
        assert_eq!(telegram_speed_items(&t, &tg.doc), None);
        let items = telegram_speed_menu(&t, tg.doc);
        assert_eq!(telegram_speed_items(&t, &tg.doc), Some(items.clone()));
        assert!(t.fetched().is_empty(), "a name was read");

        // Another menu (a message's own) is not the speed menu.
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        let menu = t.classed(MENU, "", "btn-menu contextmenu", tg.doc);
        for _ in 0..4 {
            t.classed(RADIO_BUTTON, "", "btn-menu-item", menu);
        }
        assert_eq!(telegram_speed_items(&t, &tg.doc), None);
        // A speed menu with other than four items is not trusted.
        let t = FakeTree::new();
        let tg = t.telegram_chat();
        let items = telegram_speed_menu(&t, tg.doc);
        let menu = t.parent(&items[0]).unwrap();
        t.classed(RADIO_BUTTON, "", "btn-menu-item", menu);
        assert_eq!(telegram_speed_items(&t, &tg.doc), None);
    }

    #[test]
    fn telegram_speed_is_the_one_selected_item() {
        let (y, n) = (Some(true), Some(false));
        assert_eq!(telegram_speed_of(&[n, y, n, n]), Some(1));
        assert_eq!(telegram_speed_of(&[n, n, n, y]), Some(3));
        assert_eq!(TELEGRAM_SPEEDS[3], 2.0);
        // None, two, or an unreadable item: unknown, so nothing is changed.
        assert_eq!(telegram_speed_of(&[n, n, n, n]), None);
        assert_eq!(telegram_speed_of(&[y, n, n, y]), None);
        assert_eq!(telegram_speed_of(&[n, y, None, n]), None);
        assert_eq!(telegram_speed_of(&[n, y, n]), None);
    }

    /// A `wait` that grants more time about 20 times, then says the budget is gone: a
    /// regression that keeps polling fails an assertion instead of hanging the test.
    fn waits() -> impl FnMut() -> bool {
        let mut calls = 0;
        move || {
            calls += 1;
            calls < 20
        }
    }

    /// The voice note under (x, y) on WhatsApp, as these tests ask for it: anything else the
    /// pick finds there is not one.
    fn find_note(t: &FakeTree, x: i32, y: i32) -> Result<Note<usize>, Miss> {
        match find_target(t, x, y, Site::WhatsApp, true)? {
            Target::VoiceNote(note) => Ok(note),
            _ => Err(Miss::NotANote),
        }
    }

    /// What a pick saved; a pick that offered to listen instead fails the test.
    fn saved_of(outcome: Outcome<usize>) -> Saved {
        match outcome {
            Outcome::Saved { saved, .. } => saved,
            Outcome::Listen(_) => panic!("the pick offered to listen"),
        }
    }

    fn found(t: &FakeTree) -> Note<usize> {
        match find_note(t, 100, 150) {
            Ok(n) => n,
            Err(e) => panic!("no note: {e:?}"),
        }
    }

    #[test]
    fn voice_row_under_slider_is_found_with_its_length() {
        let t = FakeTree::new();
        let (doc, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        let slider = t.find_all(&row, SLIDER)[0];
        t.hit.set(Some(slider));
        let note = found(&t);
        assert_eq!(note.row, row);
        assert_eq!(note.document, doc);
        assert_eq!(note.length_secs, Some(94));
        assert_eq!(note.bubble, rect(50, 110, 300, 190));
    }

    #[test]
    fn document_hit_searches_the_rows() {
        let t = FakeTree::new();
        let (doc, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        // A text row above and below, so the rectangle decides.
        let above = t.add(DATA_ITEM, ROW_NAME, Some(doc));
        t.with_rect(above, rect(0, 0, 500, 100));
        let below = t.add(DATA_ITEM, ROW_NAME, Some(doc));
        t.with_rect(below, rect(0, 200, 500, 300));
        t.hit.set(Some(doc));
        let note = found(&t);
        assert_eq!(note.row, row);
        assert_eq!(note.document, doc);

        // Between rows: nothing.
        let t2 = FakeTree::new();
        let (doc2, _) = t2.voice_chat("Abrir opciones del mensaje", "Descargar");
        t2.hit.set(Some(doc2));
        assert_eq!(find_note(&t2, 100, 700).err(), Some(Miss::NotANote));
    }

    #[test]
    fn text_row_is_not_a_voice_note() {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "", None);
        let row = t.add(DATA_ITEM, ROW_NAME, Some(doc));
        t.with_rect(row, rect(0, 100, 500, 200));
        let text = t.add(50020, "hola", Some(row));
        // A slider whose value is not a voice note's position/length does not count either.
        let slider = t.add(SLIDER, "Volumen", Some(row));
        t.with_value(slider, "50");
        t.add(BUTTON, "Abrir opciones del mensaje", Some(row));
        t.hit.set(Some(text));
        assert_eq!(find_note(&t, 100, 150).err(), Some(Miss::NotANote));
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn english_and_spanish_labels_save_the_note() {
        for (options, download) in [
            ("Abrir opciones del mensaje", "Descargar"),
            ("Open message options", "Download"),
        ] {
            let t = FakeTree::new();
            let (_, row) = t.voice_chat(options, download);
            t.hit.set(Some(row));
            let note = found(&t);
            assert_eq!(save_note(&t, &note, || {}, || false), Ok(()));
            assert_eq!(t.invoked(), vec![options.to_string(), download.to_string()]);
        }
    }

    #[test]
    fn reaction_only_menu_invokes_nothing() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Reaccionar al mensaje de Ana", "Descargar");
        t.hit.set(Some(row));
        let note = found(&t);
        assert_eq!(
            save_note(&t, &note, || {}, || false),
            Err(Miss::CouldNotSave)
        );
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn menu_without_download_closes_the_menu() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Fijar");
        t.hit.set(Some(row));
        let note = found(&t);
        let mut polls = 0;
        let result = save_note(
            &t,
            &note,
            || {},
            || {
                polls += 1;
                polls < 3
            },
        );
        assert_eq!(result, Err(Miss::CouldNotSave));
        assert_eq!(polls, 3);
        assert_eq!(
            t.invoked(),
            vec!["Abrir opciones del mensaje", "Abrir opciones del mensaje"]
        );
        assert!(!t.menu_open.get());
    }

    #[test]
    fn failed_invokes_are_a_miss() {
        // The options button cannot be invoked: nothing else is tried.
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let note = found(&t);
        t.failing
            .borrow_mut()
            .push("Abrir opciones del mensaje".into());
        assert_eq!(
            save_note(&t, &note, || {}, waits()),
            Err(Miss::CouldNotSave)
        );
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje"]);

        // Download cannot be invoked: the menu is closed again.
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let note = found(&t);
        t.failing.borrow_mut().push("Descargar".into());
        assert_eq!(
            save_note(&t, &note, || {}, waits()),
            Err(Miss::CouldNotSave)
        );
        assert_eq!(
            t.invoked(),
            vec![
                "Abrir opciones del mensaje",
                "Descargar",
                "Abrir opciones del mensaje"
            ]
        );
    }

    #[test]
    fn download_button_of_a_never_loaded_note_is_not_the_menu_item() {
        let t = FakeTree::new();
        // A menu item that only starts with the label, listed before the real one: a prefix
        // or substring match would take it.
        let (_, row) = t.voice_chat_menu(
            "Abrir opciones del mensaje",
            &[
                "Responder",
                "Descargar mensaje de voz",
                "Descargar",
                "Eliminar",
            ],
        );
        // The never-loaded note's button, and a Button named exactly like the menu item.
        t.add(BUTTON, "Descargar mensaje de voz", Some(row));
        t.add(BUTTON, "Descargar", Some(row));
        t.hit.set(Some(row));
        let note = found(&t);
        assert_eq!(save_note(&t, &note, || {}, || false), Ok(()));
        // The Download invoked is the MenuItem; neither Button nor the longer item is touched.
        assert_eq!(
            t.invoked_typed(),
            vec![
                (BUTTON, "Abrir opciones del mensaje".to_string()),
                (MENU_ITEM, "Descargar".to_string()),
            ]
        );
    }

    #[test]
    fn menu_that_opens_during_the_last_wait_is_still_used() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let note = found(&t);
        t.menu_manual.set(true);
        // The budget runs out, but the menu opened meanwhile: one last poll finds it.
        let result = save_note(
            &t,
            &note,
            || {},
            || {
                t.menu_open.set(true);
                false
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje", "Descargar"]);
    }

    /// document > row > chain of `depth - 1` panes > hit: the hit is `depth` steps below the row.
    fn deep_hit(depth: usize) -> FakeTree {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        let mut at = row;
        for _ in 0..depth {
            at = t.add(GROUP, "", Some(at));
        }
        t.hit.set(Some(at));
        t
    }

    #[test]
    fn walk_stops_after_twelve_parents() {
        assert!(find_note(&deep_hit(12), 100, 150).is_ok());
        assert_eq!(
            find_note(&deep_hit(13), 100, 150).err(),
            Some(Miss::NotANote)
        );
    }

    /// document > `panes` panes > row > slider: the row is `panes + 1` steps below the document.
    fn deep_row(panes: usize) -> FakeTree {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "", None);
        let mut at = doc;
        for _ in 0..panes {
            at = t.add(GROUP, "", Some(at));
        }
        let row = t.add(DATA_ITEM, ROW_NAME, Some(at));
        t.with_rect(row, rect(0, 100, 500, 200));
        let slider = t.add(SLIDER, "", Some(row));
        t.with_value(slider, "0:00/0:10");
        t.hit.set(Some(slider));
        t
    }

    #[test]
    fn walk_to_the_document_allows_deep_rows_but_is_bounded() {
        // The row is 64 steps below the document: found. 65: given up.
        assert!(find_note(&deep_row(63), 100, 150).is_ok());
        assert_eq!(
            find_note(&deep_row(64), 100, 150).err(),
            Some(Miss::NotANote)
        );
    }

    #[test]
    fn bubble_falls_back_to_the_row() {
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "", None);
        let row = t.add(DATA_ITEM, ROW_NAME, Some(doc));
        t.with_rect(row, rect(0, 100, 500, 200));
        let slider = t.add(SLIDER, "", Some(row));
        t.with_value(slider, "0:00/0:10");
        t.hit.set(Some(slider));
        assert_eq!(found(&t).bubble, rect(0, 100, 500, 200));
    }

    #[test]
    fn nothing_under_the_pointer_is_not_a_note() {
        let t = FakeTree::new();
        assert_eq!(find_note(&t, 1, 1).err(), Some(Miss::NotANote));
    }

    #[test]
    fn slider_lengths_parse() {
        assert_eq!(parse_length("0:00/1:34"), Some(94));
        assert_eq!(parse_length("1:02:03/1:10:00"), Some(4200));
        assert_eq!(parse_length("0:12"), None);
        assert_eq!(parse_length(""), None);
        assert_eq!(parse_length("abc"), None);
        assert_eq!(parse_length("0:00/abc"), None);
        assert_eq!(parse_length("abc/1:34"), None);
        assert_eq!(parse_length("0:00/1:34/2:00"), None);
        assert_eq!(parse_length("0:00/"), None);
        assert_eq!(parse_length("0:00/-1:34"), None);
        assert_eq!(parse_length("0:00/99999999999:00"), None);
        assert_eq!(parse_length("0:00/18446744073709551615:00"), None);
        assert_eq!(parse_length("0:00/18446744073709551615:00:00"), None);
        assert_eq!(parse_length("0:00/0:18446744073709551615"), None);
        // Each part fits a u64, but minutes * 60 + seconds overflows in the add.
        assert_eq!(
            parse_length("0:00/307445734561825860:18446744073709551615"),
            None
        );
    }

    #[test]
    fn sites_are_recognised() {
        let site = |exe, title| site_of(exe, title);
        assert_eq!(
            site("chrome.exe", "(3) WhatsApp - Google Chrome"),
            Some(Site::WhatsApp)
        );
        assert_eq!(site("WhatsApp.Root.exe", "WhatsApp"), Some(Site::WhatsApp));
        assert_eq!(site("MSEDGE.EXE", "whatsapp web"), Some(Site::WhatsApp));
        assert_eq!(
            site("firefox.exe", "WhatsApp - Firefox"),
            Some(Site::WhatsApp)
        );
        assert_eq!(site("Code.exe", "WhatsApp notes"), None);
        assert_eq!(site("chrome.exe", "Gmail"), None);
        assert_eq!(
            site("chrome.exe", "Instagram • Mensajes - Google Chrome"),
            Some(Site::Instagram)
        );
        assert_eq!(site("brave.exe", "instagram"), Some(Site::Instagram));
        assert_eq!(site("msedge.exe", "Instagram"), Some(Site::Instagram));
        assert_eq!(site("firefox.exe", "Instagram"), None);
        assert_eq!(site("Code.exe", "Instagram"), None);
    }

    #[test]
    fn only_chromium_browsers_are_listened_to() {
        for exe in ["chrome.exe", "MSEDGE.EXE", "brave.exe"] {
            assert!(listens_in(exe), "{exe}");
        }
        for exe in ["firefox.exe", "WhatsApp.Root.exe", "Code.exe"] {
            assert!(!listens_in(exe), "{exe}");
        }
    }

    const BIG: Option<(i32, i32)> = Some((300, 200));

    fn target(t: &FakeTree, site: Site, exe_listens: bool) -> Result<Target<usize>, Miss> {
        find_target(t, 100, 150, site, exe_listens)
    }

    #[test]
    fn sticker_row_is_a_sticker_with_its_area() {
        for sound in STICKER_SOUND_LABELS {
            let t = FakeTree::new();
            let (_, row, bubble, buttons) =
                t.media_chat(&[(sound, None), ("Sticker de gato", Some((150, 150)))]);
            t.hit.set(Some(row));
            let Ok(Target::Sticker(sticker)) = target(&t, Site::WhatsApp, true) else {
                panic!("not a sticker");
            };
            assert_eq!(sticker.sound, buttons[0]);
            assert_eq!(sticker.picture, buttons[1]);
            assert_eq!(sticker.area, rect(50, 110, 200, 260));
            assert_eq!(sticker.bubble, t.rect(&bubble).unwrap());
            assert!(t.invoked().is_empty());
        }
    }

    #[test]
    fn an_animated_sticker_without_an_image_is_a_sticker() {
        // Seen on the device: an animated sticker's picture is a 286 px button with no Image.
        let t = FakeTree::new();
        let (_, row, bubble, buttons) = t.media_chat(&[("Sonido del sticker", None)]);
        let picture = t.add(BUTTON, "Sticker sin etiquetas", Some(bubble));
        t.with_rect(picture, rect(50, 110, 336, 396));
        t.hit.set(Some(row));
        let Ok(Target::Sticker(sticker)) = target(&t, Site::WhatsApp, true) else {
            panic!("not a sticker");
        };
        assert_eq!(sticker.sound, buttons[0]);
        assert_eq!(sticker.picture, picture);
        assert_eq!(sticker.area, rect(50, 110, 336, 396));
    }

    #[test]
    fn a_sticker_picture_under_a_hundred_pixels_is_no_sticker() {
        for size in [(99, 150), (150, 99)] {
            let t = FakeTree::new();
            let (_, row, _, _) =
                t.media_chat(&[("Sonido del sticker", None), ("Icono", Some(size))]);
            t.hit.set(Some(row));
            assert_eq!(target(&t, Site::WhatsApp, true).err(), Some(Miss::NotANote));
        }
    }

    #[test]
    fn a_sticker_without_a_sound_button_is_a_silent_sticker() {
        // A still sticker (a button around a big image), in a browser the app listens to or not.
        for listens in [true, false] {
            let t = FakeTree::new();
            let (_, row, _, _) = t.media_chat(&[("Sticker de gato", BIG)]);
            t.hit.set(Some(row));
            assert_eq!(
                target(&t, Site::WhatsApp, listens).err(),
                Some(Miss::SilentSticker)
            );
            assert!(t.invoked().is_empty());
        }
        // An animated one: a big button with no Image inside.
        let t = FakeTree::new();
        let (_, row, bubble, _) = t.media_chat(&[]);
        let picture = t.add(BUTTON, "Sticker sin etiquetas", Some(bubble));
        t.with_rect(picture, rect(50, 110, 336, 396));
        t.hit.set(Some(row));
        assert_eq!(
            target(&t, Site::WhatsApp, true).err(),
            Some(Miss::SilentSticker)
        );
    }

    #[test]
    fn a_small_button_named_sticker_is_no_silent_sticker() {
        // A sender called "Sticker…" is a small button, not a sticker's picture.
        let t = FakeTree::new();
        let (_, row, _, _) = t.media_chat(&[("Stickers del grupo", None)]);
        t.hit.set(Some(row));
        assert_eq!(target(&t, Site::WhatsApp, true).err(), Some(Miss::NotANote));
        // And a photo stays nothing to transcribe.
        let t = FakeTree::new();
        let (_, row, _, _) = t.media_chat(&[("Abrir foto", BIG)]);
        t.hit.set(Some(row));
        assert_eq!(target(&t, Site::WhatsApp, true).err(), Some(Miss::NotANote));
    }

    #[test]
    fn sticker_in_firefox_is_no_listen() {
        let t = FakeTree::new();
        let (_, row, _, _) = t.media_chat(&[("Sonido del sticker", None), ("Sticker", BIG)]);
        t.hit.set(Some(row));
        assert_eq!(
            target(&t, Site::WhatsApp, false).err(),
            Some(Miss::NoListen)
        );
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn single_video_row_is_a_video_with_its_length() {
        for (name, secs) in [("0:31", 31), ("1:02:03", 3723)] {
            let t = FakeTree::new();
            // An avatar's small picture in another button does not make an album.
            let (doc, row, bubble, _) = t.media_chat(&[("Ana", Some((32, 32))), (name, BIG)]);
            t.hit.set(Some(row));
            let Ok(Target::Video(note)) = target(&t, Site::WhatsApp, true) else {
                panic!("not a video");
            };
            assert_eq!((note.row, note.document), (row, doc));
            assert_eq!(note.length_secs, Some(secs));
            assert_eq!(note.bubble, t.rect(&bubble).unwrap());
            assert!(t.invoked().is_empty());
        }
    }

    #[test]
    fn a_video_is_saved_through_the_menu_and_a_sticker_is_not() {
        let t = FakeTree::new();
        let (_, row, _, _) = t.media_chat(&[("0:31", BIG)]);
        t.hit.set(Some(row));
        let clock = Clock::new();
        let (result, _) = pick_outcome(&t, &clock, MENU_POLL);
        let Ok(Outcome::Saved { saved, kind }) = result else {
            panic!("not saved");
        };
        assert_eq!(kind, Kind::Video);
        assert_eq!(saved.length_secs, Some(31));
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje", "Descargar"]);

        // A voice note is saved as one.
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let (result, _) = pick_outcome(&t, &Clock::new(), MENU_POLL);
        assert!(matches!(
            result,
            Ok(Outcome::Saved {
                kind: Kind::VoiceNote,
                ..
            })
        ));

        // A sticker comes back with its elements, nothing invoked.
        let t = FakeTree::new();
        let (_, row, _, buttons) = t.media_chat(&[("Sonido del sticker", None), ("Sticker", BIG)]);
        t.hit.set(Some(row));
        let (result, stages) = pick_outcome(&t, &Clock::new(), MENU_POLL);
        let Ok(Outcome::Listen(Target::Sticker(sticker))) = result else {
            panic!("not offered to listen");
        };
        assert_eq!(sticker.sound, buttons[0]);
        assert_eq!(stages.found, Some(0));
        assert_eq!(stages.download, None);
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn album_row_is_an_album_and_nothing_is_invoked() {
        let albums: [&[(&str, Option<(i32, i32)>)]; 3] = [
            &[("0:31", BIG), ("0:12", BIG)],
            &[("0:31", BIG), ("Foto", BIG)],
            &[("Foto 1", BIG), ("Foto 2", BIG)],
        ];
        for media in albums {
            let t = FakeTree::new();
            let (_, row, _, _) = t.media_chat(media);
            t.hit.set(Some(row));
            assert_eq!(target(&t, Site::WhatsApp, true).err(), Some(Miss::Album));
            let (result, _) = pick_outcome(&t, &Clock::new(), MENU_POLL);
            assert_eq!(result.err(), Some(Miss::Album));
            assert!(t.invoked().is_empty());
        }
    }

    #[test]
    fn photo_row_is_nothing() {
        let t = FakeTree::new();
        let (_, row, _, _) = t.media_chat(&[("Foto", BIG)]);
        t.hit.set(Some(row));
        assert_eq!(target(&t, Site::WhatsApp, true).err(), Some(Miss::NotANote));
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn voice_note_still_found_first() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        // The same row also holds buttons that would make it a sticker or a video.
        t.add(BUTTON, "Sonido del sticker", Some(row));
        t.add(BUTTON, "0:31", Some(row));
        t.hit.set(Some(row));
        let Ok(Target::VoiceNote(note)) = target(&t, Site::WhatsApp, false) else {
            panic!("not a voice note");
        };
        assert_eq!(note.length_secs, Some(94));
    }

    fn player_of(t: &FakeTree) -> Player<usize> {
        match target(t, Site::Instagram, true) {
            Ok(Target::Player(player)) => player,
            Ok(_) => panic!("not a player"),
            Err(miss) => panic!("no player: {miss:?}"),
        }
    }

    #[test]
    fn instagram_player_is_found_from_the_slider() {
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir", "Ver transcripción"]);
        t.hit.set(Some(chat.slider));
        let player = player_of(&t);
        assert_eq!(player.play, chat.buttons[0]);
        assert_eq!(player.slider, chat.slider);
        assert_eq!(player.bubble, rect(300, 200, 600, 260));
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn instagram_player_is_found_from_the_play_button() {
        for play in PLAY_LABELS {
            let t = FakeTree::new();
            let chat = t.instagram_chat(&[play]);
            t.hit.set(Some(chat.buttons[0]));
            assert_eq!(player_of(&t).play, chat.buttons[0]);
        }
    }

    #[test]
    fn instagram_player_found_inside_a_waveform_button() {
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir", "Forma de onda"]);
        // The hit is a group inside the waveform button, two steps below the player.
        let inner = t.add(GROUP, "", Some(chat.buttons[1]));
        t.hit.set(Some(inner));
        assert_eq!(player_of(&t).play, chat.buttons[0]);
    }

    #[test]
    fn instagram_walk_stops_after_four_parents() {
        for (depth, found) in [(4, true), (5, false)] {
            let t = FakeTree::new();
            let chat = t.instagram_chat(&["Reproducir"]);
            let mut at = chat.player;
            for _ in 0..depth {
                at = t.add(GROUP, "", Some(at));
            }
            t.hit.set(Some(at));
            let result = target(&t, Site::Instagram, true);
            assert_eq!(result.is_ok(), found, "depth {depth}");
            if !found {
                assert_eq!(result.err(), Some(Miss::NotANote));
            }
        }
    }

    #[test]
    fn instagram_reads_no_name_outside_the_player() {
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir", "Ver transcripción", "Forma de onda"]);
        t.hit.set(Some(chat.slider));
        let (result, _) = pick_outcome_on(&t, Site::Instagram);
        assert!(matches!(result, Ok(Outcome::Listen(Target::Player(_)))));
        // Only the player's direct buttons had their names fetched: not one of the message
        // bubbles and chats around it, which sit beside it and beside its ancestors.
        let mut buttons = chat.buttons.clone();
        buttons.sort_unstable();
        assert_eq!(t.fetched(), buttons);
        assert!(chat.texts.iter().all(|m| !t.fetched().contains(m)));

        // Pointing at a message names nothing at all.
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir"]);
        t.hit.set(chat.texts.last().copied());
        let (result, _) = pick_outcome_on(&t, Site::Instagram);
        assert_eq!(result.err(), Some(Miss::NotANote));
        assert!(t.fetched().is_empty());
    }

    fn pick_outcome_on(t: &FakeTree, site: Site) -> (Result<Outcome<usize>, Miss>, Stages) {
        let clock = Clock::new();
        find_and_save(
            t,
            100,
            150,
            site,
            true,
            clock.pressed,
            || clock.now(),
            clock.sleep_by(MENU_POLL),
        )
    }

    #[test]
    fn instagram_never_offers_ver_transcripcion() {
        for label in ["Ver transcripción", "See transcription"] {
            // Beside the play button: the play button is the target, nothing is invoked.
            let t = FakeTree::new();
            let chat = t.instagram_chat(&[label, "Reproducir"]);
            t.hit.set(Some(chat.slider));
            let (result, _) = pick_outcome_on(&t, Site::Instagram);
            let Ok(Outcome::Listen(Target::Player(player))) = result else {
                panic!("no player");
            };
            assert_eq!(t.name_of(player.play), "Reproducir");
            assert!(t.invoked().is_empty());

            // Alone: no play button, no target.
            let t = FakeTree::new();
            let chat = t.instagram_chat(&[label]);
            t.hit.set(Some(chat.slider));
            assert_eq!(
                target(&t, Site::Instagram, true).err(),
                Some(Miss::NotANote)
            );
            assert!(t.invoked().is_empty());
        }
    }

    #[test]
    fn instagram_player_without_a_range_is_still_found() {
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Play"]);
        t.nodes.borrow_mut()[chat.slider].range = None;
        t.hit.set(Some(chat.slider));
        assert_eq!(player_of(&t).slider, chat.slider);
        t.nodes.borrow_mut()[chat.slider].range = Some((0.0, 0.0));
        assert_eq!(player_of(&t).slider, chat.slider);
    }

    /// A reply quoting a voice message: the quote's player has the play button alone (pressing
    /// it plays nothing), the message's own player has more buttons and the same length.
    /// Returns (chat, the quote's player, the quote's slider).
    fn quoted_chat(t: &FakeTree) -> (Instagram, usize, usize) {
        let chat = t.instagram_chat(&["Reproducir", "Ver transcripción"]);
        let (quote, slider, _) =
            t.another_player(&chat, &["Reproducir"], 28.5, rect(700, 400, 900, 440));
        (chat, quote, slider)
    }

    #[test]
    fn instagram_quote_listens_to_its_message() {
        let t = FakeTree::new();
        let (chat, _, quote_slider) = quoted_chat(&t);
        t.hit.set(Some(quote_slider));
        let player = player_of(&t);
        assert_eq!(player.play, chat.buttons[0]);
        assert_eq!(player.slider, chat.slider);
        // The card stays beside the quote, where the user pointed.
        assert_eq!(player.bubble, rect(700, 400, 900, 440));
        assert!(t.invoked().is_empty());
        // Names read: the two players' own buttons, never a message.
        assert!(chat.texts.iter().all(|m| !t.fetched().contains(m)));
    }

    #[test]
    fn instagram_message_itself_is_not_redirected() {
        let t = FakeTree::new();
        let (chat, _, _) = quoted_chat(&t);
        t.hit.set(Some(chat.slider));
        let player = player_of(&t);
        assert_eq!(player.play, chat.buttons[0]);
        assert_eq!(player.bubble, rect(300, 200, 600, 260));
    }

    #[test]
    fn instagram_quote_without_one_clear_message_is_pressed_as_before() {
        // No player of the same length: the quote's own play button, as before.
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir", "Ver transcripción"]);
        let (_, slider, buttons) =
            t.another_player(&chat, &["Reproducir"], 41.0, rect(700, 400, 900, 440));
        t.hit.set(Some(slider));
        assert_eq!(player_of(&t).play, buttons[0]);

        // Two players of that length: which one is quoted can't be told.
        let t = FakeTree::new();
        let (chat, _, quote_slider) = quoted_chat(&t);
        t.another_player(
            &chat,
            &["Reproducir", "Ver transcripción"],
            28.5,
            rect(300, 600, 600, 660),
        );
        t.hit.set(Some(quote_slider));
        let player = player_of(&t);
        assert_ne!(player.play, chat.buttons[0]);
        assert_eq!(player.slider, quote_slider);

        // Another quote of the same message is no message to listen to either.
        let t = FakeTree::new();
        let chat = t.instagram_chat(&["Reproducir"]);
        let (_, slider, buttons) =
            t.another_player(&chat, &["Reproducir"], 28.5, rect(700, 400, 900, 440));
        t.hit.set(Some(slider));
        assert_eq!(player_of(&t).play, buttons[0]);
    }

    #[test]
    fn instagram_slider_without_a_button_is_no_player() {
        let t = FakeTree::new();
        let root = t.add(GROUP, "", None);
        let slider = t.add(SLIDER, "", Some(root));
        t.with_range(slider, 0.0, 10.0);
        t.hit.set(Some(slider));
        assert_eq!(
            target(&t, Site::Instagram, true).err(),
            Some(Miss::NotANote)
        );
    }

    /// A clock that only moves when the test or a sleep moves it.
    struct Clock {
        pressed: Instant,
        at: Cell<Instant>,
        sleeps: Cell<u32>,
    }

    impl Clock {
        fn new() -> Self {
            let pressed = Instant::now();
            Clock {
                pressed,
                at: Cell::new(pressed),
                sleeps: Cell::new(0),
            }
        }
        fn now(&self) -> Instant {
            self.at.get()
        }
        fn advance(&self, by: Duration) {
            self.at.set(self.at.get() + by);
        }
        /// A sleep that moves the clock by `by` whatever it was asked for, and gives up the
        /// test after 100 sleeps instead of hanging it.
        fn sleep_by(&self, by: Duration) -> impl FnMut(Duration) + '_ {
            move |_| {
                self.sleeps.set(self.sleeps.get() + 1);
                assert!(self.sleeps.get() < 100, "the menu poll never ends");
                self.advance(by);
            }
        }
    }

    fn pick_staged(
        t: &FakeTree,
        clock: &Clock,
        sleep_by: Duration,
    ) -> (Result<Saved, Miss>, Stages) {
        let (result, stages) = pick_outcome(t, clock, sleep_by);
        (result.map(saved_of), stages)
    }

    fn pick_outcome(
        t: &FakeTree,
        clock: &Clock,
        sleep_by: Duration,
    ) -> (Result<Outcome<usize>, Miss>, Stages) {
        find_and_save(
            t,
            100,
            150,
            Site::WhatsApp,
            true,
            clock.pressed,
            || clock.now(),
            clock.sleep_by(sleep_by),
        )
    }

    fn pick(t: &FakeTree, clock: &Clock, sleep_by: Duration) -> Result<Saved, Miss> {
        pick_staged(t, clock, sleep_by).0
    }

    #[test]
    fn a_pick_in_time_saves_the_note() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let clock = Clock::new();
        assert_eq!(
            pick(&t, &clock, MENU_POLL),
            Ok(Saved {
                length_secs: Some(94),
                bubble: rect(50, 110, 300, 190),
            })
        );
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje", "Descargar"]);
    }

    #[test]
    fn a_whole_pick_reads_no_row_name() {
        // Hit-testing returned the document, so every row of the chat is searched; each row
        // and the document carry a name the fake tree refuses to give.
        let t = FakeTree::new();
        let (doc, _) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        for top in [0, 200, 300] {
            let text = t.add(DATA_ITEM, ROW_NAME, Some(doc));
            t.with_rect(text, rect(0, top, 500, top + 100));
        }
        t.hit.set(Some(doc));
        let clock = Clock::new();
        assert!(pick(&t, &clock, MENU_POLL).is_ok());
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje", "Descargar"]);
    }

    #[test]
    #[should_panic(expected = "not a button or menu item")]
    fn the_fake_tree_refuses_a_row_name() {
        // The guard every pick test relies on.
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        let _ = t.name(&row);
    }

    #[test]
    fn find_past_its_budget_is_slow() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let clock = Clock::new();
        // A cold worker took the whole budget before the first read: the browser was slow,
        // the pointer may well be on a note.
        clock.advance(FIND_BUDGET);
        assert_eq!(pick(&t, &clock, MENU_POLL), Err(Miss::Slow));
        assert!(t.invoked().is_empty());
    }

    /// A tree whose every read takes `per_read` on the clock.
    struct SlowTree<'a> {
        inner: &'a FakeTree,
        clock: &'a Clock,
        per_read: Duration,
    }

    impl Tree for SlowTree<'_> {
        type El = usize;

        fn at(&self, x: i32, y: i32) -> Option<usize> {
            self.clock.advance(self.per_read);
            self.inner.at(x, y)
        }
        fn control_type(&self, e: &usize) -> Option<i32> {
            self.clock.advance(self.per_read);
            self.inner.control_type(e)
        }
        fn name(&self, e: &usize) -> Option<String> {
            self.clock.advance(self.per_read);
            self.inner.name(e)
        }
        fn rect(&self, e: &usize) -> Option<Rect> {
            self.clock.advance(self.per_read);
            self.inner.rect(e)
        }
        fn parent(&self, e: &usize) -> Option<usize> {
            self.clock.advance(self.per_read);
            self.inner.parent(e)
        }
        fn find_all(&self, root: &usize, control_type: i32) -> Vec<usize> {
            self.clock.advance(self.per_read);
            self.inner.find_all(root, control_type)
        }
        fn children(&self, e: &usize) -> Vec<usize> {
            self.clock.advance(self.per_read);
            self.inner.children(e)
        }
        fn child_buttons(&self, e: &usize) -> Vec<usize> {
            self.clock.advance(self.per_read);
            self.inner.child_buttons(e)
        }
        fn value(&self, e: &usize) -> Option<String> {
            self.clock.advance(self.per_read);
            self.inner.value(e)
        }
        fn class_name(&self, e: &usize) -> Option<String> {
            self.clock.advance(self.per_read);
            self.inner.class_name(e)
        }
        fn descendants(&self, e: &usize) -> Vec<usize> {
            self.clock.advance(self.per_read);
            self.inner.descendants(e)
        }
        fn range(&self, e: &usize) -> Option<(f64, f64)> {
            self.clock.advance(self.per_read);
            self.inner.range(e)
        }
        fn invoke(&self, e: &usize) -> bool {
            self.clock.advance(self.per_read);
            self.inner.invoke(e)
        }
    }

    fn slow_pick(inner: &FakeTree, clock: &Clock, per_read: Duration) -> Result<Saved, Miss> {
        let t = SlowTree {
            inner,
            clock,
            per_read,
        };
        find_and_save(
            &t,
            100,
            150,
            Site::WhatsApp,
            true,
            clock.pressed,
            || clock.now(),
            clock.sleep_by(MENU_POLL),
        )
        .0
        .map(saved_of)
    }

    #[test]
    fn a_find_that_runs_out_of_its_budget_is_slow_not_a_missing_note() {
        // Nothing under the pointer, but the very first read took longer than the budget:
        // the answer is not to be trusted.
        let t = FakeTree::new();
        let clock = Clock::new();
        assert_eq!(
            slow_pick(&t, &clock, FIND_BUDGET + Duration::from_millis(1)),
            Err(Miss::Slow)
        );
        // A note is there, but the walk to it ran over the budget.
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        let clock = Clock::new();
        assert_eq!(
            slow_pick(&t, &clock, Duration::from_millis(100)),
            Err(Miss::Slow)
        );
        assert!(t.invoked().is_empty());
    }

    #[test]
    fn a_quick_look_with_no_note_is_not_a_note() {
        let t = FakeTree::new();
        let clock = Clock::new();
        assert_eq!(
            slow_pick(&t, &clock, Duration::from_millis(1)),
            Err(Miss::NotANote)
        );
        // A text row, read quickly.
        let t = FakeTree::new();
        let doc = t.add(DOCUMENT, "", None);
        let row = t.add(DATA_ITEM, ROW_NAME, Some(doc));
        t.with_rect(row, rect(0, 100, 500, 200));
        t.hit.set(Some(row));
        let clock = Clock::new();
        assert_eq!(
            slow_pick(&t, &clock, Duration::from_millis(1)),
            Err(Miss::NotANote)
        );
    }

    #[test]
    fn the_menu_gets_one_second_from_the_options_invoke() {
        let t = FakeTree::new();
        // The menu never shows Download.
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Fijar");
        t.hit.set(Some(row));
        let clock = Clock::new();
        // Found 300 ms after the press: the menu's second starts at the invoke, not the press.
        clock.advance(Duration::from_millis(300));
        assert_eq!(pick(&t, &clock, MENU_POLL), Err(Miss::CouldNotSave));
        assert_eq!(clock.sleeps.get(), 20, "1 s in 50 ms looks");
        assert_eq!(
            t.invoked(),
            vec!["Abrir opciones del mensaje", "Abrir opciones del mensaje"]
        );
    }

    #[test]
    fn a_pick_past_three_seconds_touches_nothing_more() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        t.menu_manual.set(true);
        let clock = Clock::new();
        // A hung app: the one wait lasts past the abandon time. The menu then opens, but the
        // pick neither invokes Download nor closes the menu any more.
        let (result, stages) = find_and_save(
            &t,
            100,
            150,
            Site::WhatsApp,
            true,
            clock.pressed,
            || clock.now(),
            |_| {
                clock.advance(ABANDON_AFTER);
                t.menu_open.set(true);
            },
        );
        // The browser did not answer in time: its own miss, not "could not save".
        assert_eq!(result.err(), Some(Miss::Slow));
        assert_eq!(t.invoked(), vec!["Abrir opciones del mensaje"]);
        // The note was found at once; the menu and the download never came.
        assert_eq!(stages.found, Some(0));
        assert_eq!(stages.menu, None);
        assert_eq!(stages.download, None);
    }

    #[test]
    fn a_menu_without_download_inside_the_time_is_not_slow() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Fijar");
        t.hit.set(Some(row));
        let clock = Clock::new();
        // The whole menu second ran and ended well before the abandon time.
        let (result, stages) = pick_staged(&t, &clock, MENU_POLL);
        assert_eq!(result, Err(Miss::CouldNotSave));
        assert_eq!(stages.menu, None);
    }

    #[test]
    fn stages_say_when_each_step_finished() {
        let t = FakeTree::new();
        let (_, row) = t.voice_chat("Abrir opciones del mensaje", "Descargar");
        t.hit.set(Some(row));
        t.menu_manual.set(true);
        let clock = Clock::new();
        clock.advance(Duration::from_millis(300));
        // The menu opens during the first wait, 50 ms after the options button.
        let (result, stages) = find_and_save(
            &t,
            100,
            150,
            Site::WhatsApp,
            true,
            clock.pressed,
            || clock.now(),
            |_| {
                clock.advance(MENU_POLL);
                t.menu_open.set(true);
            },
        );
        assert!(result.is_ok());
        assert_eq!(
            stages,
            Stages {
                point: Some(300),
                found: Some(300),
                menu: Some(350),
                download: Some(350),
            }
        );
    }

    #[test]
    fn stages_of_a_miss_stop_where_it_stopped() {
        // Nothing under the pointer: the lookup returned, nothing was found.
        let t = FakeTree::new();
        let clock = Clock::new();
        let (result, stages) = pick_staged(&t, &clock, MENU_POLL);
        assert_eq!(result, Err(Miss::NotANote));
        assert_eq!(
            stages,
            Stages {
                point: Some(0),
                ..Stages::default()
            }
        );
    }

    #[test]
    fn a_line_shows_every_stage_and_a_dash_for_each_missing_one() {
        let all = PressTimings {
            checks: Some(1),
            window: Some(2),
            queued: Some(3),
            stages: Stages {
                point: Some(4),
                found: Some(5),
                menu: Some(6),
                download: Some(7),
            },
        };
        assert_eq!(
            all.line(),
            "voice notes: pick stages ms: checks=1 window=2 queued=3 point=4 found=5 menu=6 download=7"
        );
        let abandoned = PressTimings {
            checks: Some(1),
            window: Some(2),
            ..PressTimings::default()
        };
        assert_eq!(
            abandoned.line(),
            "voice notes: pick stages ms: checks=1 window=2 queued=- point=- found=- menu=- download=-"
        );
    }

    #[cfg(windows)]
    #[test]
    fn control_type_ids_match_the_sdk() {
        use windows::Win32::UI::Accessibility::{
            UIA_ButtonControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
            UIA_GroupControlTypeId, UIA_ImageControlTypeId, UIA_MenuItemControlTypeId,
            UIA_SliderControlTypeId,
        };
        assert_eq!(BUTTON, UIA_ButtonControlTypeId.0);
        assert_eq!(MENU_ITEM, UIA_MenuItemControlTypeId.0);
        assert_eq!(SLIDER, UIA_SliderControlTypeId.0);
        assert_eq!(DATA_ITEM, UIA_DataItemControlTypeId.0);
        assert_eq!(DOCUMENT, UIA_DocumentControlTypeId.0);
        assert_eq!(IMAGE, UIA_ImageControlTypeId.0);
        assert_eq!(GROUP, UIA_GroupControlTypeId.0);
    }
}

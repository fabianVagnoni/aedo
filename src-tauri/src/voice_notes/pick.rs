//! Finding the WhatsApp voice note under the pointer, and saving it through WhatsApp's own
//! "Download" menu item. Pure logic over the [`Tree`] trait and a clock: the real UI Automation
//! tree is in `pick_uia`; the tests use a fake tree and a fake clock.
//!
//! The pick reads only control types, rectangles, a slider's value and the names of buttons and
//! menu items it compares with known labels. It never reads message text: a chat row's name is
//! its message, so [`Tree::name`] is only ever called on a [`LABELLED`] control type, and the
//! real tree fetches no other element's name (see [`Tree`]).
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md §1 and §5.3.

use std::cell::Cell;
use std::time::{Duration, Instant, SystemTime};

use crate::vocabulary::capture::Rect;

/// UIA control type ids (`UIA_ButtonControlTypeId` and so on), here so the pure logic builds
/// without the Windows SDK. A test pins them to the SDK.
pub(crate) const BUTTON: i32 = 50000;
pub(crate) const MENU_ITEM: i32 = 50011;
pub(crate) const SLIDER: i32 = 50015;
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
const WHATSAPP_DESKTOP: &str = "WhatsApp.Root.exe";

/// Whether the process `exe` (image name) with window `title` shows WhatsApp.
pub(crate) fn is_whatsapp(exe: &str, title: &str) -> bool {
    if exe.eq_ignore_ascii_case(WHATSAPP_DESKTOP) {
        return true;
    }
    BROWSERS.iter().any(|b| exe.eq_ignore_ascii_case(b))
        && title.to_lowercase().contains("whatsapp")
}

/// `m:ss` or `h:mm:ss` in seconds.
fn parse_clock(text: &str) -> Option<u32> {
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

/// The accessibility tree as the search needs it. An element is a cheap handle; `at`, `parent`
/// and `find_all` return elements with control type and rectangle already cached, and
/// `find_all` for a [`LABELLED`] control type their name too. No other element's name is
/// fetched: the element under the pointer, its ancestors and the rows and sliders searched
/// carry none.
pub(crate) trait Tree {
    type El: Clone;
    fn at(&self, x: i32, y: i32) -> Option<Self::El>;
    fn control_type(&self, e: &Self::El) -> Option<i32>;
    /// The name of a button or menu item that `find_all` returned, to compare with known
    /// labels. Called on nothing else; an implementation gives no name for any other control
    /// type (the fake tree in the tests panics).
    fn name(&self, e: &Self::El) -> Option<String>;
    fn rect(&self, e: &Self::El) -> Option<Rect>;
    fn parent(&self, e: &Self::El) -> Option<Self::El>;
    fn find_all(&self, root: &Self::El, control_type: i32) -> Vec<Self::El>;
    fn value(&self, e: &Self::El) -> Option<String>;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Miss {
    /// The pointer is not on a voice note.
    NotANote,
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

/// The voice note under (x, y), if there is one.
pub(crate) fn find_note<T: Tree>(t: &T, x: i32, y: i32) -> Result<Note<T::El>, Miss> {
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

    let (row, document) = match (row, document) {
        (Some(row), _) => {
            let document = ancestor(t, &row, DOCUMENT).ok_or(Miss::NotANote)?;
            (row, document)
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
            (row, document)
        }
        (None, None) => return Err(Miss::NotANote),
    };

    // A voice note holds a slider whose value reads position/length.
    let (slider, length) = t
        .find_all(&row, SLIDER)
        .into_iter()
        .find_map(|s| {
            let length = parse_length(&t.value(&s)?)?;
            Some((s, length))
        })
        .ok_or(Miss::NotANote)?;
    let bubble = t
        .parent(&slider)
        .and_then(|p| t.rect(&p))
        .or_else(|| t.rect(&row))
        .or_else(|| t.rect(&slider))
        .ok_or(Miss::NotANote)?;

    Ok(Note {
        row,
        document,
        length_secs: Some(length),
        bubble,
    })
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
    fn value(&self, e: &T::El) -> Option<String> {
        self.open().then(|| self.tree.value(e)).flatten()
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

/// What a pick hands the claim: the note's length, where its bubble and WhatsApp's window
/// are (physical px), and when Download was invoked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Picked {
    pub length_secs: Option<u32>,
    pub bubble: Rect,
    pub window: Rect,
    pub invoked: SystemTime,
}

/// The whole pick for a press at `pressed`: finds the note under (x, y) within
/// [`FIND_BUDGET`] (a tree with no note there is [`Miss::NotANote`]; one that ran out of the budget is
/// [`Miss::Slow`]; nothing is invoked either way), then saves it, giving the
/// menu [`MENU_BUDGET`] from the options invoke and looking every 50 ms. Past
/// [`ABANDON_AFTER`] the tree reads as empty and nothing more is invoked: a save that fails
/// after that is [`Miss::Slow`], not [`Miss::CouldNotSave`]. `now` is the clock and `sleep`
/// waits on it. The [`Stages`] come back with the result, whatever it is.
pub(crate) fn find_and_save<T: Tree>(
    tree: &T,
    x: i32,
    y: i32,
    pressed: Instant,
    now: impl Fn() -> Instant,
    mut sleep: impl FnMut(Duration),
) -> (Result<Saved, Miss>, Stages) {
    let timed = Timed {
        tree,
        now,
        cutoff: Cell::new(pressed + FIND_BUDGET),
        first_invoke: Cell::new(None),
        pointed: Cell::new(None),
    };
    let since_press = |at: Instant| at.saturating_duration_since(pressed).as_millis();
    let mut stages = Stages::default();
    let found = find_note(&timed, x, y);
    stages.point = timed.pointed.get().map(since_press);
    let note = match found {
        Ok(note) => note,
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
            (Ok(saved), stages)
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
        parent: Option<usize>,
        /// Only visible once the options button was invoked.
        in_menu: bool,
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
            }
        }

        fn add(&self, control_type: i32, name: &str, parent: Option<usize>) -> usize {
            let mut nodes = self.nodes.borrow_mut();
            nodes.push(Node {
                control_type,
                name: (!name.is_empty()).then(|| name.to_string()),
                rect: None,
                value: None,
                parent,
                in_menu: false,
            });
            nodes.len() - 1
        }

        fn with_rect(&self, i: usize, r: Rect) -> usize {
            self.nodes.borrow_mut()[i].rect = Some(r);
            i
        }

        fn with_value(&self, i: usize, v: &str) -> usize {
            self.nodes.borrow_mut()[i].value = Some(v.to_string());
            i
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
            let bubble = self.add(50026, "", Some(row));
            self.with_rect(bubble, rect(50, 110, 300, 190));
            let slider = self.add(
                SLIDER,
                "Barra deslizante de progreso de nota de voz",
                Some(bubble),
            );
            self.with_value(slider, "0:00/1:34");
            self.add(BUTTON, "Reproducir mensaje de voz", Some(bubble));
            let group = self.add(50026, "Acciones de mensajes", Some(row));
            self.add(BUTTON, "Responder al mensaje", Some(group));
            self.add(BUTTON, options, Some(group));
            for label in menu {
                self.menu_item(label, doc);
            }
            (doc, row)
        }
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
            (0..count)
                .filter(|&i| {
                    let nodes = self.nodes.borrow();
                    let n = &nodes[i];
                    n.control_type == control_type && (!n.in_menu || self.menu_open.get())
                })
                .filter(|&i| self.is_under(i, *root))
                .collect()
        }
        fn value(&self, e: &usize) -> Option<String> {
            self.nodes.borrow()[*e].value.clone()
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

    /// A `wait` that grants more time about 20 times, then says the budget is gone: a
    /// regression that keeps polling fails an assertion instead of hanging the test.
    fn waits() -> impl FnMut() -> bool {
        let mut calls = 0;
        move || {
            calls += 1;
            calls < 20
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
            at = t.add(50026, "", Some(at));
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
            at = t.add(50026, "", Some(at));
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
    fn whatsapp_windows_are_recognised() {
        assert!(is_whatsapp("chrome.exe", "(3) WhatsApp - Google Chrome"));
        assert!(is_whatsapp("WhatsApp.Root.exe", "WhatsApp"));
        assert!(is_whatsapp("MSEDGE.EXE", "whatsapp web"));
        assert!(!is_whatsapp("Code.exe", "WhatsApp notes"));
        assert!(!is_whatsapp("chrome.exe", "Gmail"));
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
        find_and_save(
            t,
            100,
            150,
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
        fn value(&self, e: &usize) -> Option<String> {
            self.clock.advance(self.per_read);
            self.inner.value(e)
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
            clock.pressed,
            || clock.now(),
            clock.sleep_by(MENU_POLL),
        )
        .0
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
            clock.pressed,
            || clock.now(),
            |_| {
                clock.advance(ABANDON_AFTER);
                t.menu_open.set(true);
            },
        );
        // The browser did not answer in time: its own miss, not "could not save".
        assert_eq!(result, Err(Miss::Slow));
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
            UIA_MenuItemControlTypeId, UIA_SliderControlTypeId,
        };
        assert_eq!(BUTTON, UIA_ButtonControlTypeId.0);
        assert_eq!(MENU_ITEM, UIA_MenuItemControlTypeId.0);
        assert_eq!(SLIDER, UIA_SliderControlTypeId.0);
        assert_eq!(DATA_ITEM, UIA_DataItemControlTypeId.0);
        assert_eq!(DOCUMENT, UIA_DocumentControlTypeId.0);
    }
}

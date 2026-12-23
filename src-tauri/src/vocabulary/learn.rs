//! Learned and blocked words (spec 5.6, S4).
//!
//! A screen word the person says in two separate dictations becomes a learned word: it joins
//! every dictation's list, after My words, until it falls off the end (200 words, the least
//! recently used go first) or the person removes it. A removed word is blocked: extraction and
//! learning skip it from then on. The block list keeps a salted SHA-256 of the folded word,
//! never the word itself.
//!
//! A sighting needs the decoder's own evidence: a term the corrector's phonetic rule wrote in a
//! dictation (either pass) gets no sighting from it, nor do the words inside it or a term holding
//! it (screen "Zyphrex" inside a written "Zyphrex Labs"), because a phonetic fix has the precision
//! of an S1 insertion and learned words are permanent. The decoder or boost writing the term, or
//! the same-letters rule restoring its spelling, counts. Common words and all-common compounds
//! are never learned, whatever extraction let through.
//!
//! "Separate" means two dictations in different windows, or in one window at least 10 minutes
//! apart, so repeating a sentence in one place doesn't count twice. Dictations with no captured
//! window count as one place of their own, since they may all be in one window. The sightings
//! are kept in memory only; a window is known by a key capture computes (a hash of its handle
//! and executable), which is never logged or stored.
//!
//! A word the person typed over a few words of a dictation just pasted is learned at once, with
//! what it replaced as its alias ([`Learner::on_edited`], issue #4): the edit is the person's
//! own evidence, and the alias lets the word be written where the corrector can't reach it.
//!
//! Both lists live in `vocabulary.json` in the app data directory. This module is its only
//! writer: under `VocabularyState`'s learn lock, by atomic replace (`vocabulary.json.tmp`, then a
//! rename). The panel changes it only through [`Learner::remove`], never by writing a whole list,
//! so the panel and learning can't overwrite each other. Nothing here logs a word: counts only.

use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::active::VocabularyState;
use super::alias;
use super::edits::Correction;
use super::terms::{fold, is_all_common_compound, is_common, normalize_term};

/// The file, in the app data directory.
pub const FILE_NAME: &str = "vocabulary.json";
/// Written first, then renamed over [`FILE_NAME`].
const TMP_NAME: &str = "vocabulary.json.tmp";
/// Where an unreadable file is set aside.
const BAD_NAME: &str = "vocabulary.json.bad";
const VERSION: u32 = 1;

/// Learned words kept; the least recently used go first.
pub const MAX_LEARNED: usize = 200;
/// Blocked words kept; the oldest go first.
pub const MAX_BLOCKED: usize = 500;
/// Two sightings in one window count as separate this many minutes apart.
pub const SAME_WINDOW_MINUTES: u64 = 10;
/// Terms whose sightings are tracked at once; past it, the one seen longest ago is forgotten.
const MAX_TRACKED: usize = 1000;
/// Aliases a learned word keeps; a new one drops the oldest.
pub const MAX_ALIASES: usize = 3;

/// What the edits after one paste taught, in counts: what may be logged.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EditOutcome {
    /// Words it made learned.
    pub learned: usize,
    /// Aliases it gave words, new or learned before.
    pub aliased: usize,
}

/// What one paste did, in counts: what may be logged.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LearnOutcome {
    /// Candidate screen words the paste said (each one a sighting).
    pub sighted: usize,
    /// Words it made learned.
    pub learned: usize,
    /// Learned words it said, whose recency it updated.
    pub refreshed: usize,
}

#[derive(Serialize, Deserialize, Clone)]
struct LearnedEntry {
    term: String,
    /// Unix seconds.
    last_used: u64,
    /// What the word was heard as, from the person's edits ([`alias`]), oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct FileData {
    version: u32,
    salt: String,
    learned: Vec<LearnedEntry>,
    blocked: Vec<String>,
}

/// Where a sighting happened: a captured window, or a dictation with no captured window
/// (excluded, or capture gave nothing). Those may all be in one window, so they are one place.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Place {
    Window(u64),
    Alone,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Sighting {
    place: Place,
    /// Unix minutes.
    minute: u64,
}

/// Learned and blocked words, and the sightings that lead to learning. One lives in
/// `VocabularyState`, behind the learn lock, which also guards the file. Not `Debug`: it holds
/// words.
#[derive(Default)]
pub struct Learner {
    /// Where the file is; `None` keeps everything in memory (tests, or no data directory).
    dir: Option<PathBuf>,
    /// 32 hex characters, made on first use.
    salt: String,
    /// In the order they were learned.
    learned: Vec<LearnedEntry>,
    /// Hashes, oldest first.
    blocked: Vec<String>,
    /// Folded term to its sightings. All of a term's sightings are in one place within 10
    /// minutes: anything more and it would have been learned.
    sightings: HashMap<String, HashSet<Sighting>>,
    /// A change the file doesn't have yet: the last write failed. The next learn or remove
    /// writes again.
    dirty: bool,
}

/// Says whether a screen word is blocked, without the learn lock: what capture's `extract` gets,
/// cloned under a brief lock.
pub struct BlockedCheck {
    salt: Vec<u8>,
    hashes: HashSet<String>,
}

impl BlockedCheck {
    pub fn contains(&self, term: &str) -> bool {
        !self.hashes.is_empty() && self.hashes.contains(&hash(&self.salt, &key(term)))
    }
}

impl Learner {
    /// Loads `dir/vocabulary.json`. A missing file loads as empty; an unreadable one is renamed
    /// `vocabulary.json.bad` and loads as empty. One that can't be read at all (still failing
    /// after a few tries) loads as empty and is never written this session. Logs counts only,
    /// never the contents.
    pub fn open(dir: &Path) -> Self {
        let mut learner = Learner {
            dir: Some(dir.to_path_buf()),
            ..Default::default()
        };
        let path = dir.join(FILE_NAME);
        match read_with_retries(&path) {
            Ok(bytes) => match parse(&bytes) {
                Some(data) => learner.take(data),
                None => {
                    let moved = std::fs::rename(&path, dir.join(BAD_NAME));
                    log::warn!(
                        "[vocabulary] learned words file unreadable ({} bytes); {}",
                        bytes.len(),
                        match moved {
                            Ok(()) => format!("set aside as {BAD_NAME}"),
                            Err(e) => format!("could not set it aside: {:?}", e.kind()),
                        }
                    );
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // The file may be fine and only held for a moment: writing over it would lose
                // every learned and blocked word, so this session keeps its changes in memory.
                learner.dir = None;
                log::warn!(
                    "[vocabulary] learned words file could not be read ({:?}); changes this \
                     session stay in memory",
                    e.kind()
                );
            }
        }
        log::info!(
            "[vocabulary] {} learned and {} blocked words",
            learner.learned.len(),
            learner.blocked.len()
        );
        learner
    }

    /// Keeps a parsed file's contents, within the caps.
    fn take(&mut self, data: FileData) {
        self.salt = data.salt;
        let mut keys = HashSet::new();
        for entry in data.learned {
            if let Some(term) = normalize_term(&entry.term) {
                if keys.insert(fold(&term)) {
                    let aliases = clean_aliases(&term, entry.aliases);
                    self.learned.push(LearnedEntry {
                        term,
                        last_used: entry.last_used,
                        aliases,
                    });
                }
            }
        }
        while self.learned.len() > MAX_LEARNED {
            self.evict_least_recent();
        }
        let mut seen = HashSet::new();
        self.blocked = data
            .blocked
            .into_iter()
            .filter(|h| is_hex(h, 64) && seen.insert(h.clone()))
            .collect();
        let over = self.blocked.len().saturating_sub(MAX_BLOCKED);
        self.blocked.drain(..over);
    }

    /// Learned words, most recently used first (the later learned first on a tie).
    pub fn list(&self) -> Vec<String> {
        let mut order: Vec<usize> = (0..self.learned.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse((self.learned[i].last_used, i)));
        order
            .into_iter()
            .map(|i| self.learned[i].term.clone())
            .collect()
    }

    /// Every learned word's aliases, as `(alias, word)`.
    pub fn aliases(&self) -> Vec<(String, String)> {
        self.learned
            .iter()
            .flat_map(|entry| {
                entry
                    .aliases
                    .iter()
                    .map(|alias| (alias.clone(), entry.term.clone()))
            })
            .collect()
    }

    /// What `extract` needs to skip blocked words, cloned.
    pub fn blocked_check(&self) -> BlockedCheck {
        BlockedCheck {
            salt: unhex(&self.salt).unwrap_or_default(),
            hashes: self.blocked.iter().cloned().collect(),
        }
    }

    /// Removes a learned word and blocks it, then writes the file. A word that isn't learned is
    /// blocked all the same: the person said no to it. When the write fails the word stays
    /// removed and blocked in memory, and the next learn or remove writes the file again.
    pub fn remove(&mut self, word: &str) -> Result<(), String> {
        let key = key(word);
        if key.is_empty() {
            return Err("no word to remove".to_string());
        }
        self.learned.retain(|entry| fold(&entry.term) != key);
        self.sightings.remove(&key);
        let hash = self.hash(&key);
        self.blocked.retain(|known| known != &hash);
        self.blocked.push(hash);
        let over = self.blocked.len().saturating_sub(MAX_BLOCKED);
        self.blocked.drain(..over);
        self.save()
    }

    /// Forgets the sightings ("Use words on screen" was turned off). Learned and blocked words
    /// stay.
    pub fn clear_sightings(&mut self) {
        self.sightings.clear();
    }

    /// Spec 5.6, after a paste. See [`on_typed`].
    #[allow(clippy::too_many_arguments)]
    fn on_typed(
        &mut self,
        pasted: &str,
        ticket_screen: &[String],
        recent: &[String],
        my_words: &[String],
        phonetic: &HashSet<String>,
        window_key: Option<u64>,
        now: SystemTime,
    ) -> LearnOutcome {
        let mut outcome = LearnOutcome::default();
        let text = fold(pasted);
        let secs = now
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs();

        // Recency, in memory only.
        for entry in &mut self.learned {
            if said(&text, &fold(&entry.term)) {
                entry.last_used = secs;
                outcome.refreshed += 1;
            }
        }

        let place = window_key.map_or(Place::Alone, Place::Window);
        let sighting = Sighting {
            place,
            minute: secs / 60,
        };
        let mine: HashSet<String> = my_words.iter().map(|word| key(word)).collect();
        let blocked = self.blocked_check();
        let mut considered = HashSet::new();
        for raw in ticket_screen.iter().chain(recent) {
            let Some(term) = normalize_term(raw) else {
                continue;
            };
            let key = fold(&term);
            if !considered.insert(key.clone())
                || !said(&text, &key)
                || mine.contains(&key)
                || overlaps_phonetic(&key, phonetic)
                || is_common(&term)
                || is_all_common_compound(&term)
                || self.learned.iter().any(|entry| fold(&entry.term) == key)
                || blocked.hashes.contains(&hash(&blocked.salt, &key))
            {
                continue;
            }
            outcome.sighted += 1;
            if self.sight(&key, sighting) {
                self.learned.push(LearnedEntry {
                    term,
                    last_used: secs,
                    aliases: Vec::new(),
                });
                if self.learned.len() > MAX_LEARNED {
                    self.evict_least_recent();
                }
                outcome.learned += 1;
            }
        }
        if outcome.learned > 0 || self.dirty {
            if let Err(e) = self.save() {
                log::warn!("[vocabulary] learned words not saved: {e}");
            }
        }
        outcome
    }

    /// Issue #4, after the person's edits to a paste. See [`on_edited_if`].
    fn on_edited(
        &mut self,
        corrections: &[Correction],
        my_words: &[String],
        now: SystemTime,
    ) -> EditOutcome {
        let mut outcome = EditOutcome::default();
        let secs = now
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_secs();
        let mine: HashSet<String> = my_words.iter().map(|word| key(word)).collect();
        let blocked = self.blocked_check();
        for correction in corrections {
            let Some(term) = normalize_term(&correction.term) else {
                continue;
            };
            let key = fold(&term);
            if mine.contains(&key) || blocked.hashes.contains(&hash(&blocked.salt, &key)) {
                continue;
            }
            let alias = correction
                .alias
                .as_deref()
                .and_then(alias::normalize)
                .filter(|alias| *alias != key);
            // An alias writes one word: the latest edit takes it from any other.
            if let Some(alias) = &alias {
                for entry in &mut self.learned {
                    entry.aliases.retain(|known| known != alias);
                }
            }
            let at = match self.learned.iter().position(|e| fold(&e.term) == key) {
                Some(at) => at,
                None => {
                    self.learned.push(LearnedEntry {
                        term,
                        last_used: secs,
                        aliases: Vec::new(),
                    });
                    self.sightings.remove(&key);
                    outcome.learned += 1;
                    self.learned.len() - 1
                }
            };
            let entry = &mut self.learned[at];
            entry.last_used = secs;
            if let Some(alias) = alias {
                entry.aliases.push(alias);
                if entry.aliases.len() > MAX_ALIASES {
                    entry.aliases.remove(0);
                }
                outcome.aliased += 1;
            }
            // The word just used is the most recent: never the one dropped.
            if self.learned.len() > MAX_LEARNED {
                self.evict_least_recent();
            }
        }
        if outcome.learned > 0 || outcome.aliased > 0 || self.dirty {
            if let Err(e) = self.save() {
                log::warn!("[vocabulary] learned words not saved: {e}");
            }
        }
        outcome
    }

    /// Notes a sighting of `key`. True when it makes two separate ones: then the term is learned
    /// and its sightings are dropped.
    fn sight(&mut self, key: &str, new: Sighting) -> bool {
        if let Some(seen) = self.sightings.get(key) {
            if seen.iter().any(|old| separate(old, &new)) {
                self.sightings.remove(key);
                return true;
            }
        } else if self.sightings.len() >= MAX_TRACKED {
            let stalest = self
                .sightings
                .iter()
                .min_by_key(|(_, seen)| seen.iter().map(|s| s.minute).max().unwrap_or(0))
                .map(|(key, _)| key.clone());
            if let Some(stalest) = stalest {
                self.sightings.remove(&stalest);
            }
        }
        self.sightings
            .entry(key.to_string())
            .or_default()
            .insert(new);
        false
    }

    /// Drops the least recently used learned word (the earlier learned on a tie).
    fn evict_least_recent(&mut self) {
        if let Some(oldest) =
            (0..self.learned.len()).min_by_key(|&i| (self.learned[i].last_used, i))
        {
            self.learned.remove(oldest);
        }
    }

    /// The block-list hash of a folded term, making the salt first if there is none yet.
    fn hash(&mut self, key: &str) -> String {
        self.ensure_salt();
        hash(&unhex(&self.salt).unwrap_or_default(), key)
    }

    fn ensure_salt(&mut self) {
        if !is_hex(&self.salt, 32) {
            self.salt = new_salt();
        }
    }

    /// Writes the file: `vocabulary.json.tmp`, then a rename over `vocabulary.json` (on Windows
    /// `std::fs::rename` replaces an existing file). Called under the learn lock. Does nothing
    /// without a directory.
    fn save(&mut self) -> Result<(), String> {
        self.ensure_salt();
        let written = self.write();
        self.dirty = written.is_err();
        written
    }

    fn write(&self) -> Result<(), String> {
        let Some(dir) = &self.dir else {
            return Ok(());
        };
        let data = FileData {
            version: VERSION,
            salt: self.salt.clone(),
            learned: self.learned.clone(),
            blocked: self.blocked.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{:?}", e.kind()))?;
        let tmp = dir.join(TMP_NAME);
        let written = std::fs::File::create(&tmp).and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        });
        written.map_err(|e| format!("{:?}", e.kind()))?;
        // Another program (an indexer, an antivirus) can hold the file for a moment.
        let mut attempt = 0;
        loop {
            match std::fs::rename(&tmp, dir.join(FILE_NAME)) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 3 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(format!("{:?}", e.kind())),
            }
        }
    }
}

/// Whether two sightings are in separate dictations (spec 5.6): different places, or one place
/// at least 10 minutes apart. Dictations with no captured window are one place: they pair with a
/// sighting in a known window, or with each other by the 10 minutes.
fn separate(old: &Sighting, new: &Sighting) -> bool {
    old.place != new.place || old.minute.abs_diff(new.minute) >= SAME_WINDOW_MINUTES
}

/// Reads the file, trying again a few times when another program holds it for a moment. A
/// missing file fails at once.
fn read_with_retries(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut attempt = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && attempt < 3 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            read => return read,
        }
    }
}

/// The file's contents, or `None` when it isn't a version-1 file with a valid salt.
fn parse(bytes: &[u8]) -> Option<FileData> {
    let data: FileData = serde_json::from_slice(bytes).ok()?;
    (data.version == VERSION && is_hex(&data.salt, 32)).then_some(data)
}

/// Whether `s` is `len` lowercase hex digits.
fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// 16 random bytes as 32 hex characters.
fn new_salt() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Not expected on any supported system. The standard library's hasher keys are random
        // per process, which is still a salt nobody can guess in advance.
        log::warn!("[vocabulary] no system randomness for the block-list salt; using a fallback");
        use std::hash::BuildHasher;
        let state = std::collections::hash_map::RandomState::new();
        let a = state.hash_one(SystemTime::now()).to_le_bytes();
        let b = state.hash_one(std::process::id()).to_le_bytes();
        bytes[..8].copy_from_slice(&a);
        bytes[8..].copy_from_slice(&b);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether the folded `text` holds the folded term `key` as a whole word: no letter, digit or
/// `_` right before or after it.
fn said(text: &str, key: &str) -> bool {
    if key.is_empty() {
        return false;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(key).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(word)
            && !text[at + key.len()..].chars().next().is_some_and(word)
    })
}

/// Whether the folded `key` and a term the phonetic rule wrote hold one another as whole words
/// (the same term included): the decoder did not write those words, so a paste saying them
/// is no evidence the person did.
fn overlaps_phonetic(key: &str, phonetic: &HashSet<String>) -> bool {
    phonetic
        .iter()
        .any(|written| said(written, key) || said(key, written))
}

/// A stored word's aliases that are still valid, distinct and not the word itself, the newest
/// [`MAX_ALIASES`].
fn clean_aliases(term: &str, stored: Vec<String>) -> Vec<String> {
    let word = fold(term);
    let mut aliases: Vec<String> = Vec::new();
    for alias in stored.iter().filter_map(|raw| alias::normalize(raw)) {
        if alias != word && !aliases.contains(&alias) {
            aliases.push(alias);
        }
    }
    let over = aliases.len().saturating_sub(MAX_ALIASES);
    aliases.drain(..over);
    aliases
}

/// The folded form a term is compared and hashed by.
fn key(term: &str) -> String {
    fold(&normalize_term(term).unwrap_or_else(|| term.trim().to_string()))
}

/// Hex SHA-256 of the salt's bytes followed by the folded term.
fn hash(salt: &[u8], key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(key.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// A paste was typed: learns the screen words it said a second time (spec 5.6).
///
/// A candidate is in `ticket_screen` (this dictation's screen words) or `recent` (recently
/// seen), appears as a whole word in `pasted` ignoring case and accents, and is not in
/// `my_words`, learned or blocked. It does not overlap `phonetic` either (folded terms the
/// corrector's phonetic rule wrote in this dictation: no evidence the person said them, nor the
/// words inside them, nor a term holding one), and is neither a
/// common word nor an all-common compound. Each paste that says it is a sighting at (window, minute);
/// `window_key` `None` (no captured window) is a place of its own. The term is learned on its
/// second sighting in another place, or in the same place at least 10 minutes from an earlier
/// one. Learned words the paste says get `now` as their last use, in memory; the file is written
/// only when the list changes.
#[allow(clippy::too_many_arguments)]
pub fn on_typed(
    state: &VocabularyState,
    pasted: &str,
    ticket_screen: &[String],
    recent: &[String],
    my_words: &[String],
    phonetic: &HashSet<String>,
    window_key: Option<u64>,
    now: SystemTime,
) -> LearnOutcome {
    on_typed_if(
        state,
        pasted,
        ticket_screen,
        recent,
        my_words,
        phonetic,
        window_key,
        now,
        &|| true,
    )
}

/// [`on_typed`], doing nothing unless `still_on()` holds once the learn lock is taken: the
/// switch can be turned off while a paste is on its way, and the switch writes the setting
/// before it clears the sightings, so a paste either sees it off or has its sighting cleared.
#[allow(clippy::too_many_arguments)]
pub(super) fn on_typed_if(
    state: &VocabularyState,
    pasted: &str,
    ticket_screen: &[String],
    recent: &[String],
    my_words: &[String],
    phonetic: &HashSet<String>,
    window_key: Option<u64>,
    now: SystemTime,
    still_on: &dyn Fn() -> bool,
) -> LearnOutcome {
    let mut learner = state.learner();
    if !still_on() {
        return LearnOutcome::default();
    }
    let outcome = learner.on_typed(
        pasted,
        ticket_screen,
        recent,
        my_words,
        phonetic,
        window_key,
        now,
    );
    if outcome.learned > 0 {
        log::info!(
            "[vocabulary] learned {} words from the screen; {} learned in all",
            outcome.learned,
            learner.learned.len()
        );
    }
    outcome
}

/// The person edited a paste: learns each corrected word at once, with what it replaced as its
/// alias (issue #4). A word in `my_words` or blocked is skipped; one learned already gets the
/// alias and counts as used now. An alias moves from any word that had it, and a word keeps its
/// newest 3. Nothing happens unless `still_on()` holds once the learn lock is taken. The
/// corrections come from [`super::edits`], which keeps only rare words that sound like what they
/// replaced.
pub(super) fn on_edited_if(
    state: &VocabularyState,
    corrections: &[Correction],
    my_words: &[String],
    now: SystemTime,
    still_on: &dyn Fn() -> bool,
) -> EditOutcome {
    let mut learner = state.learner();
    if !still_on() {
        return EditOutcome::default();
    }
    let outcome = learner.on_edited(corrections, my_words, now);
    if outcome.learned > 0 || outcome.aliased > 0 {
        log::info!(
            "[vocabulary] from edits: learned {} words, {} aliases; {} learned in all",
            outcome.learned,
            outcome.aliased,
            learner.learned.len()
        );
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    const T0: u64 = 1_800_000_000;

    /// No phonetic fixes in the dictation.
    fn none() -> HashSet<String> {
        HashSet::new()
    }

    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn file_bytes(dir: &Path) -> Vec<u8> {
        std::fs::read(dir.join(FILE_NAME)).expect("the file was written")
    }

    /// One paste saying `pasted`, with `screen` on this dictation's screen.
    fn typed(
        learner: &mut Learner,
        pasted: &str,
        screen: &[&str],
        window: Option<u64>,
        secs: u64,
    ) -> LearnOutcome {
        learner.on_typed(pasted, &list(screen), &[], &[], &none(), window, at(secs))
    }

    #[test]
    fn learns_after_two_sightings_in_different_windows() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        // First sighting: not yet.
        let first = typed(
            &mut learner,
            "Call Zyphrex today",
            &["Zyphrex"],
            Some(1),
            T0,
        );
        assert_eq!((first.sighted, first.learned), (1, 0));
        // The same window a minute later: one place, too close in time.
        typed(
            &mut learner,
            "Zyphrex again",
            &["Zyphrex"],
            Some(1),
            T0 + 60,
        );
        assert!(learner.list().is_empty());
        // Not said as a whole word: no sighting.
        let partial = typed(
            &mut learner,
            "the Zyphrexes",
            &["Zyphrex"],
            Some(2),
            T0 + 90,
        );
        assert_eq!(partial.sighted, 0);
        assert!(learner.list().is_empty());
        // Another window: learned, and saved with its last use.
        let second = typed(
            &mut learner,
            "about zyphrex.",
            &["Zyphrex"],
            Some(2),
            T0 + 120,
        );
        assert_eq!(second.learned, 1);
        assert_eq!(learner.list(), list(&["Zyphrex"]));
        let saved = String::from_utf8(file_bytes(dir.path())).unwrap();
        assert!(saved.contains("\"Zyphrex\""), "{saved}");
        assert!(saved.contains(&(T0 + 120).to_string()), "{saved}");
        assert_eq!(Learner::open(dir.path()).list(), list(&["Zyphrex"]));

        // A recently seen word counts like a screen word, and accents and case fold.
        let mut learner = Learner::default();
        learner.on_typed(
            "Etxeberría called",
            &[],
            &list(&["Etxeberría"]),
            &[],
            &none(),
            Some(1),
            at(T0),
        );
        learner.on_typed(
            "etxeberria called",
            &[],
            &list(&["Etxeberría"]),
            &[],
            &none(),
            Some(2),
            at(T0),
        );
        assert_eq!(learner.list(), list(&["Etxeberría"]));

        // A word the paste doesn't say is never sighted, however often it is on screen.
        let mut learner = Learner::default();
        for window in 0..5 {
            typed(&mut learner, "nothing here", &["Zyphrex"], Some(window), T0);
        }
        assert!(learner.list().is_empty());
    }

    #[test]
    fn uncaptured_dictations_are_one_place() {
        // Dictations with no captured window (excluded, or capture gave nothing) may all be in
        // one window: seconds apart they are one place, however many there are.
        let mut learner = Learner::default();
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], None, T0);
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], None, T0 + 5);
        typed(
            &mut learner,
            "Okonkwo here",
            &["Okonkwo"],
            None,
            T0 + 9 * 60,
        );
        assert!(learner.list().is_empty());
        // Ten minutes after the first, as in one window: learned.
        typed(
            &mut learner,
            "Okonkwo here",
            &["Okonkwo"],
            None,
            T0 + 10 * 60,
        );
        assert_eq!(learner.list(), list(&["Okonkwo"]));

        // One with no captured window and one in a known window: two places.
        let mut learner = Learner::default();
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], None, T0);
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], Some(3), T0 + 5);
        assert_eq!(learner.list(), list(&["Okonkwo"]));
        let mut learner = Learner::default();
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], Some(3), T0);
        typed(&mut learner, "Okonkwo here", &["Okonkwo"], None, T0 + 5);
        assert_eq!(learner.list(), list(&["Okonkwo"]));
    }

    #[test]
    fn same_window_needs_ten_minutes() {
        let mut learner = Learner::default();
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(7), T0);
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(7), T0 + 5 * 60);
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(7), T0 + 9 * 60);
        assert!(learner.list().is_empty());
        // Ten minutes after the first sighting.
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(7), T0 + 10 * 60);
        assert_eq!(learner.list(), list(&["Zyphrex"]));
    }

    #[test]
    fn never_learns_my_words_or_blocked() {
        let mut learner = Learner::default();
        // Okonkwo was learned and then removed: blocked.
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(1), T0);
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(2), T0);
        learner.remove("Okonkwo").unwrap();
        // Kowalczyk is learned already.
        typed(&mut learner, "Kowalczyk", &["Kowalczyk"], Some(1), T0);
        typed(&mut learner, "Kowalczyk", &["Kowalczyk"], Some(2), T0);
        assert_eq!(learner.list(), list(&["Kowalczyk"]));

        let mine = list(&["zyphrex"]);
        let screen = list(&["Zyphrex", "OKONKWO", "Kowalczyk"]);
        for window in 3..8 {
            let outcome = learner.on_typed(
                "Zyphrex, Okonkwo and Kowalczyk",
                &screen,
                &[],
                &mine,
                &none(),
                Some(window),
                at(T0 + 60),
            );
            assert_eq!(outcome.sighted, 0);
            assert_eq!(outcome.refreshed, 1);
        }
        assert_eq!(learner.list(), list(&["Kowalczyk"]));
    }

    #[test]
    fn never_learns_common_words_or_compounds() {
        // Common words ("handy", "llama") and compounds of them ("localStorage") are never
        // learned, even when a caller hands them over as screen words in many windows.
        let mut learner = Learner::default();
        let screen = [
            "Handy",
            "Llama",
            "localStorage",
            "sessionStorage",
            "Zyphrex",
        ];
        for window in 1..5 {
            typed(
                &mut learner,
                "handy, llama, localStorage, sessionStorage and Zyphrex",
                &screen,
                Some(window),
                T0,
            );
        }
        assert_eq!(learner.list(), list(&["Zyphrex"]));
    }

    #[test]
    fn phonetic_terms_get_no_sighting() {
        // The paste says Zyphrex in two windows, but the phonetic rule wrote it each time.
        let mut learner = Learner::default();
        let phonetic: HashSet<String> = [fold("Zyphrex")].into_iter().collect();
        for window in 1..4 {
            let outcome = learner.on_typed(
                "Call Zyphrex",
                &list(&["Zyphrex"]),
                &[],
                &[],
                &phonetic,
                Some(window),
                at(T0),
            );
            assert_eq!(outcome.sighted, 0);
        }
        assert!(learner.list().is_empty());
        // Only the dictation it was written in loses the sighting: two others still count.
        typed(&mut learner, "Call Zyphrex", &["Zyphrex"], Some(5), T0);
        typed(&mut learner, "Call Zyphrex", &["Zyphrex"], Some(6), T0);
        assert_eq!(learner.list(), list(&["Zyphrex"]));
    }

    #[test]
    fn words_overlapping_a_phonetic_term_get_no_sighting() {
        // The phonetic rule wrote the My words "Zyphrex Labs" and "Okonkwo": the decoder wrote
        // neither, so the paste is no evidence for the screen word "Zyphrex" inside the first,
        // nor for the screen term "Okonkwo Industries" holding the second.
        let mut learner = Learner::default();
        let phonetic: HashSet<String> = [fold("Zyphrex Labs"), fold("Okonkwo")]
            .into_iter()
            .collect();
        for window in 1..4 {
            let outcome = learner.on_typed(
                "Call Zyphrex Labs and Okonkwo Industries",
                &list(&["Zyphrex", "Okonkwo Industries"]),
                &[],
                &[],
                &phonetic,
                Some(window),
                at(T0),
            );
            assert_eq!(outcome.sighted, 0);
        }
        assert!(learner.list().is_empty());
        // Only whole words overlap: "Zyphrexa" shares letters, not a word, and still counts.
        let outcome = learner.on_typed(
            "Call Zyphrex Labs and Zyphrexa",
            &list(&["Zyphrexa"]),
            &[],
            &[],
            &phonetic,
            Some(9),
            at(T0),
        );
        assert_eq!(outcome.sighted, 1);
    }

    fn fix(term: &str, alias: Option<&str>) -> Correction {
        Correction {
            term: term.to_string(),
            alias: alias.map(str::to_string),
        }
    }

    /// Issue #4: an edit teaches its word at once, with its alias, and both survive a restart.
    #[test]
    fn an_edit_learns_its_word_and_alias_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        let outcome = learner.on_edited(
            &[
                fix("kubectl", Some("Cube Control")),
                fix("Iratxe", Some("hirache")),
            ],
            &[],
            at(T0),
        );
        assert_eq!(
            outcome,
            EditOutcome {
                learned: 2,
                aliased: 2
            }
        );
        assert_eq!(learner.list(), list(&["Iratxe", "kubectl"]));
        let mut aliases = Learner::open(dir.path()).aliases();
        aliases.sort();
        assert_eq!(
            aliases,
            vec![
                ("cube control".to_string(), "kubectl".to_string()),
                ("hirache".to_string(), "Iratxe".to_string()),
            ]
        );
        // A word learned already gets the alias; one alias writes one word, the latest.
        let outcome = learner.on_edited(&[fix("KUBECTL", Some("cube cuttle"))], &[], at(T0 + 9));
        assert_eq!(outcome.learned, 0);
        assert_eq!(outcome.aliased, 1);
        learner.on_edited(&[fix("Typesense", Some("hirache"))], &[], at(T0 + 10));
        let mut aliases = learner.aliases();
        aliases.sort();
        assert_eq!(
            aliases,
            vec![
                ("cube control".to_string(), "kubectl".to_string()),
                ("cube cuttle".to_string(), "kubectl".to_string()),
                ("hirache".to_string(), "Typesense".to_string()),
            ]
        );
    }

    #[test]
    fn an_edit_skips_my_words_blocked_words_and_bad_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        learner.remove("Okonkwo").unwrap();
        let outcome = learner.on_edited(
            &[
                fix("Zyphrex", Some("ziff rex")),
                fix("okonkwo", Some("on cone go")),
                // A single common word is no alias; the word itself is still learned.
                fix("Marc", Some("mark")),
                // An alias that is the word itself, ignoring case and accents, is none.
                fix("Anxel", Some("ánxel")),
                fix("not a term!", Some("whatever")),
            ],
            &list(&["zyphrex"]),
            at(T0),
        );
        assert_eq!(
            outcome,
            EditOutcome {
                learned: 2,
                aliased: 0
            }
        );
        assert_eq!(learner.list(), list(&["Anxel", "Marc"]));
        assert!(learner.aliases().is_empty());
    }

    /// A word keeps its newest 3 aliases, and removing it takes them along.
    #[test]
    fn aliases_are_capped_and_go_with_their_word() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        for (i, alias) in ["ira chay", "ira che", "ira tse", "hira che"]
            .iter()
            .enumerate()
        {
            learner.on_edited(&[fix("Iratxe", Some(alias))], &[], at(T0 + i as u64));
        }
        let aliases: Vec<String> = learner.aliases().into_iter().map(|(a, _)| a).collect();
        assert_eq!(aliases, list(&["ira che", "ira tse", "hira che"]));
        learner.remove("Iratxe").unwrap();
        assert!(learner.aliases().is_empty());
        let text = String::from_utf8(file_bytes(dir.path())).unwrap();
        assert!(!text.contains("ira"), "{text}");
        // Blocked now: another edit doesn't bring it back.
        learner.on_edited(&[fix("Iratxe", Some("ira che"))], &[], at(T0 + 9));
        assert!(learner.list().is_empty());
    }

    /// A file from before aliases loads, and stored aliases are cleaned on load.
    #[test]
    fn stored_aliases_are_cleaned_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let salt = "0123456789abcdef0123456789abcdef";
        let file = format!(
            r#"{{"version":1,"salt":"{salt}","learned":[
                {{"term":"Okonkwo","last_used":5}},
                {{"term":"Iratxe","last_used":6,"aliases":["Hirache","the","HIRACHE","iratxe","a b c d","ira che","ira tse","ira chay"]}}
            ],"blocked":[]}}"#
        );
        std::fs::write(dir.path().join(FILE_NAME), file).unwrap();
        let learner = Learner::open(dir.path());
        assert_eq!(learner.list(), list(&["Iratxe", "Okonkwo"]));
        let aliases: Vec<String> = learner.aliases().into_iter().map(|(a, _)| a).collect();
        assert_eq!(aliases, list(&["ira che", "ira tse", "ira chay"]));
    }

    #[test]
    fn removing_blocks_relearning() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(1), T0);
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(2), T0);
        assert_eq!(learner.list(), list(&["Okonkwo"]));
        assert!(String::from_utf8(file_bytes(dir.path()))
            .unwrap()
            .contains("Okonkwo"));

        learner.remove("Okonkwo").unwrap();
        assert!(learner.list().is_empty());
        // The file holds a hash, not the word, in any case.
        let bytes = file_bytes(dir.path());
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(!text.to_lowercase().contains("okonkwo"), "{text}");
        let data: FileData = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data.blocked.len(), 1);
        assert_eq!(data.blocked[0].len(), 64);
        assert!(data.blocked[0].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(data.salt.len(), 32);

        // Never learned again, here or after a restart; extraction is told it is blocked.
        for window in 3..6 {
            typed(&mut learner, "okónkwo", &["OKONKWO"], Some(window), T0);
        }
        assert!(learner.list().is_empty());
        let mut reopened = Learner::open(dir.path());
        assert!(reopened.blocked_check().contains("okonkwo"));
        assert!(!reopened.blocked_check().contains("Zyphrex"));
        for window in 3..6 {
            typed(&mut reopened, "Okonkwo", &["Okonkwo"], Some(window), T0);
        }
        assert!(reopened.list().is_empty());
    }

    #[test]
    fn concurrent_remove_and_learn_lose_nothing() {
        for _ in 0..100 {
            let dir = tempfile::tempdir().unwrap();
            let state = VocabularyState::with_data_dir(dir.path());
            on_typed(
                &state,
                "Okonkwo",
                &list(&["Okonkwo"]),
                &[],
                &[],
                &none(),
                Some(1),
                at(T0),
            );
            on_typed(
                &state,
                "Okonkwo",
                &list(&["Okonkwo"]),
                &[],
                &[],
                &none(),
                Some(2),
                at(T0),
            );
            assert_eq!(state.learner().list(), list(&["Okonkwo"]));

            let start = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    start.wait();
                    for window in [3, 4] {
                        on_typed(
                            &state,
                            "Call Zyphrex",
                            &list(&["Zyphrex"]),
                            &[],
                            &[],
                            &none(),
                            Some(window),
                            at(T0 + 60),
                        );
                    }
                });
                scope.spawn(|| {
                    start.wait();
                    state.learner().remove("Okonkwo").unwrap();
                });
            });

            // In memory and in the file: Zyphrex learned, Okonkwo gone and blocked.
            for learner in [&*state.learner(), &Learner::open(dir.path())] {
                assert_eq!(learner.list(), list(&["Zyphrex"]));
                assert!(learner.blocked_check().contains("Okonkwo"));
            }
        }
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), b"{\"version\": 1, \"salt\": ").unwrap();
        let mut learner = Learner::open(dir.path());
        assert!(learner.list().is_empty());
        assert!(!dir.path().join(FILE_NAME).exists());
        assert_eq!(
            std::fs::read(dir.path().join(BAD_NAME)).unwrap(),
            b"{\"version\": 1, \"salt\": "
        );
        // It works from empty, and the next write makes a good file.
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(1), T0);
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(2), T0);
        assert_eq!(Learner::open(dir.path()).list(), list(&["Zyphrex"]));

        // Valid JSON of another shape (a bad salt, a newer version) is set aside too.
        for bad in [
            r#"{"version":1,"salt":"xyz","learned":[],"blocked":[]}"#,
            r#"{"version":2,"salt":"00112233445566778899aabbccddeeff","learned":[],"blocked":[]}"#,
            r#"[]"#,
        ] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join(FILE_NAME), bad).unwrap();
            assert!(Learner::open(dir.path()).list().is_empty());
            assert!(dir.path().join(BAD_NAME).exists(), "{bad}");
        }

        // A missing file is just empty; nothing is set aside or written.
        let dir = tempfile::tempdir().unwrap();
        assert!(Learner::open(dir.path()).list().is_empty());
        assert!(!dir.path().join(BAD_NAME).exists());
        assert!(!dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn a_failed_remove_stays_blocked_and_is_written_later() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(1), T0);
        typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(2), T0);
        assert_eq!(learner.list(), list(&["Okonkwo"]));

        // A directory that can't be made: a file is in the way.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"").unwrap();
        learner.dir = Some(blocker.join("data"));
        assert!(learner.remove("Okonkwo").is_err());
        assert!(learner.dirty);
        // Removed and blocked in memory all the same.
        assert!(learner.list().is_empty());
        assert!(learner.blocked_check().contains("okonkwo"));
        for window in 3..6 {
            typed(&mut learner, "Okonkwo", &["Okonkwo"], Some(window), T0);
        }
        assert!(learner.list().is_empty());
        // The file still has the word.
        assert!(String::from_utf8(file_bytes(dir.path()))
            .unwrap()
            .contains("Okonkwo"));

        // The next dictation writes the file again, though it learns nothing.
        learner.dir = Some(dir.path().to_path_buf());
        let outcome = typed(&mut learner, "hello", &[], Some(7), T0);
        assert_eq!(outcome.learned, 0);
        assert!(!learner.dirty);
        let text = String::from_utf8(file_bytes(dir.path())).unwrap();
        assert!(!text.to_lowercase().contains("okonkwo"), "{text}");
        let reopened = Learner::open(dir.path());
        assert!(reopened.list().is_empty());
        assert!(reopened.blocked_check().contains("okonkwo"));
    }

    #[test]
    fn an_unreadable_file_is_never_written_over() {
        // A file that exists but can't be read: here a directory where the file should be.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
        let mut learner = Learner::open(dir.path());
        assert!(learner.dir.is_none());
        // The session goes on in memory.
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(1), T0);
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(2), T0);
        assert_eq!(learner.list(), list(&["Zyphrex"]));
        learner.remove("Okonkwo").unwrap();
        assert!(learner.blocked_check().contains("okonkwo"));
        assert!(dir.path().join(FILE_NAME).is_dir());
        assert!(!dir.path().join(TMP_NAME).exists());
        assert!(!dir.path().join(BAD_NAME).exists());
    }

    /// Another program holding the file for a moment at startup: the read tries again and loads
    /// it, so the file keeps its words.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_still_loads() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(1), T0);
        typed(&mut learner, "Zyphrex", &["Zyphrex"], Some(2), T0);
        let good = file_bytes(dir.path());

        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.path().join(FILE_NAME))
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(held);
        });
        let mut reopened = Learner::open(dir.path());
        release.join().unwrap();
        assert_eq!(reopened.list(), list(&["Zyphrex"]));
        assert!(reopened.dir.is_some());
        reopened.remove("Okonkwo").unwrap();
        let reread = Learner::open(dir.path());
        assert_eq!(reread.list(), list(&["Zyphrex"]));
        assert!(reread.blocked_check().contains("okonkwo"));
        assert_ne!(file_bytes(dir.path()), good);
    }

    /// Letter-only names, valid terms, distinct for each `i`.
    fn name(i: usize) -> String {
        let mut s = String::from("Zq");
        let mut n = i;
        for _ in 0..3 {
            s.push((b'a' + (n % 26) as u8) as char);
            n /= 26;
        }
        s
    }

    #[test]
    fn caps_at_200_and_500() {
        let dir = tempfile::tempdir().unwrap();
        let mut learner = Learner::open(dir.path());
        // 201 words, each learned a minute after the one before.
        for i in 0..=MAX_LEARNED {
            let term = name(i);
            let secs = T0 + 60 * i as u64;
            typed(&mut learner, &term, &[&term], Some(1), secs);
            typed(&mut learner, &term, &[&term], Some(2), secs);
        }
        let learned = learner.list();
        assert_eq!(learned.len(), MAX_LEARNED);
        // The least recently used went: the first one.
        assert_eq!(learned[0], name(MAX_LEARNED));
        assert!(!learned.contains(&name(0)));
        // Using a word keeps it: name(1) is said again, then one more word is learned, and
        // name(2), now the least recently used, goes instead.
        learner.on_typed(&name(1), &[], &[], &[], &none(), Some(1), at(T0 + 60 * 300));
        let late = name(MAX_LEARNED + 1);
        typed(&mut learner, &late, &[&late], Some(1), T0 + 60 * 301);
        typed(&mut learner, &late, &[&late], Some(2), T0 + 60 * 301);
        let learned = learner.list();
        assert_eq!(learned.len(), MAX_LEARNED);
        assert_eq!(&learned[..2], &[late.clone(), name(1)]);
        assert!(!learned.contains(&name(2)));
        // The file has the same 200, with the recency of name(1) saved by the add.
        let reopened = Learner::open(dir.path());
        assert_eq!(reopened.list(), learned);

        // 501 blocked words: the oldest block goes, so that word may be learned again.
        let mut learner = Learner::open(dir.path());
        for i in 0..=MAX_BLOCKED {
            learner.remove(&format!("Block{}", name(i))).unwrap();
        }
        assert_eq!(learner.blocked.len(), MAX_BLOCKED);
        let check = learner.blocked_check();
        assert!(!check.contains(&format!("Block{}", name(0))));
        assert!(check.contains(&format!("Block{}", name(1))));
        assert!(check.contains(&format!("Block{}", name(MAX_BLOCKED))));
        let data: FileData = serde_json::from_slice(&file_bytes(dir.path())).unwrap();
        assert_eq!(data.blocked.len(), MAX_BLOCKED);
    }
}

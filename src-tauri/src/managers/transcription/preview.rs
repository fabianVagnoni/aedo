//! Local Voice: live preview for a chunked decode (spec §5.3). A model that
//! doesn't stream (Parakeet v3) shows each chunk's text once it is decoded.

/// Where preview text goes: the overlay in the app, a recorder in a test.
/// Called with `(committed, tentative)`.
pub(super) type PreviewSink = Box<dyn FnMut(&str, &str) + Send>;

/// The text a chunked decode shows while recording.
pub(super) struct ChunkPreview {
    /// Each decoded chunk's text, in order.
    committed: Vec<String>,
    sink: PreviewSink,
}

impl ChunkPreview {
    pub(super) fn new(sink: PreviewSink) -> Self {
        Self {
            committed: Vec::new(),
            sink,
        }
    }

    /// A chunk was decoded: its text is settled. Shows it with nothing
    /// tentative, since the audio after its cut is not decoded yet.
    pub(super) fn commit(&mut self, text: &str) {
        self.committed.push(text.to_string());
        let (committed, _) = assemble(&self.committed, "");
        (self.sink)(&committed, "");
    }
}

/// The preview's `(committed, tentative)` text: the committed chunks joined
/// with single spaces, both trimmed.
pub(super) fn assemble(committed: &[String], tentative: &str) -> (String, String) {
    let committed = committed
        .iter()
        .map(|chunk| chunk.trim())
        .filter(|chunk| !chunk.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (committed, tentative.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Shown = Arc<Mutex<Vec<(String, String)>>>;

    fn recording() -> (ChunkPreview, Shown) {
        let shown: Shown = Arc::default();
        let sink = Arc::clone(&shown);
        let preview = ChunkPreview::new(Box::new(move |committed, tentative| {
            sink.lock()
                .unwrap()
                .push((committed.to_string(), tentative.to_string()));
        }));
        (preview, shown)
    }

    fn pair(committed: &str, tentative: &str) -> (String, String) {
        (committed.to_string(), tentative.to_string())
    }

    #[test]
    fn assemble_joins_committed_chunks_with_single_spaces() {
        let committed = ["Hello there.".to_string(), " How are".to_string()];
        assert_eq!(
            assemble(&committed, " you"),
            pair("Hello there. How are", "you")
        );
    }

    #[test]
    fn assemble_skips_empty_chunks() {
        let committed = ["One.".to_string(), "  ".to_string(), "Two.".to_string()];
        assert_eq!(assemble(&committed, ""), pair("One. Two.", ""));
    }

    #[test]
    fn each_committed_chunk_is_shown_with_the_ones_before() {
        let (mut preview, shown) = recording();
        preview.commit(" Hello there.");
        preview.commit("How are you?");
        assert_eq!(
            *shown.lock().unwrap(),
            vec![
                pair("Hello there.", ""),
                pair("Hello there. How are you?", "")
            ]
        );
    }
}

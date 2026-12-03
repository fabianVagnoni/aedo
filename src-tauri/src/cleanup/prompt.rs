//! The cleanup system prompt: the one the benchmark measured, in
//! `scripts/cleanup_prompt.txt` (see docs/benchmarks/cleanup.md, "Prompt").
//! The warm-up and every dictation request send exactly this text, so the
//! server's prompt cache holds it.

const PROMPT_FILE: &str = include_str!("../../../scripts/cleanup_prompt.txt");

/// The system message for the cleanup request; the raw transcript goes in
/// the user message. Changing it invalidates the benchmark: re-run
/// `scripts/bench_cleanup.ps1` first.
pub fn cleanup_system_prompt() -> &'static str {
    PROMPT_FILE.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prompt the benchmark recorded with its results, byte for byte.
    #[test]
    fn the_prompt_is_the_benchmarked_one() {
        let results: serde_json::Value = serde_json::from_str(
            include_str!(
                "../../../docs/benchmarks/cleanup-results/qwen3-4b-instruct-2507-plain.json"
            )
            .trim_start_matches('\u{feff}'),
        )
        .unwrap();
        assert_eq!(cleanup_system_prompt(), results["prompt"].as_str().unwrap());
    }

    /// A CRLF checkout would change the bytes sent (`.gitattributes` keeps
    /// the file LF).
    #[test]
    fn the_prompt_has_no_carriage_returns_or_outer_whitespace() {
        let prompt = cleanup_system_prompt();
        assert!(!prompt.contains('\r'));
        assert_eq!(prompt, prompt.trim());
    }

    #[test]
    fn the_prompt_covers_the_spanish_fillers() {
        let prompt = cleanup_system_prompt();
        for filler in ["um", "uh", "eh", "este", "\"o sea\""] {
            assert!(prompt.contains(filler), "{filler}");
        }
    }
}

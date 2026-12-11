//! How many CPU threads a speech session gets.
//!
//! transcribe.cpp's default is every logical core (16 on the owner's laptop). On a GPU only a
//! few small ops of each decoding step run on the CPU, and the threads that share them wait for
//! each other at every step: when other programs keep the cores busy, one descheduled thread
//! holds up every step. Measured with `bench_stt --threads` on the RTX 5070 (24.6 s of audio,
//! 20 runs, every core busy with a normal-priority loop): every core 819 ms median and 1127 ms
//! at worst, 4 threads 373 / 521 ms, 2 threads 282 / 329 ms; on an idle machine all three take
//! 190 to 200 ms. So a session on a GPU gets [`GPU_SESSION_THREADS`], and one on the CPU keeps
//! the library's default, since there the threads do the work (docs/benchmarks/stt.md, "CPU
//! threads").

use transcribe_cpp::SessionOptions;

/// The CPU threads of a session whose model is on a GPU.
pub(crate) const GPU_SESSION_THREADS: i32 = 2;

/// The options of a new session, for a model on a GPU or not.
pub(crate) fn session_options(on_gpu: bool) -> SessionOptions {
    SessionOptions {
        n_threads: if on_gpu { GPU_SESSION_THREADS } else { 0 },
        ..SessionOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gpu_session_gets_two_threads_and_a_cpu_one_every_core() {
        assert_eq!(session_options(true).n_threads, 2);
        // 0 is the library's default: every core.
        assert_eq!(session_options(false).n_threads, 0);
        assert_eq!(
            SessionOptions {
                n_threads: 0,
                ..session_options(true)
            },
            SessionOptions::default()
        );
    }
}

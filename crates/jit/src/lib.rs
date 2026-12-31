//! `lunite-jit` will be Lunite's just-in-time (JIT) compiler, which turns hot functions into
//! x86-64 and AArch64 machine code: its encoders, its executable memory, and its baseline and
//! optimizing tiers. Hosts will reach it through the `jit` feature of the `lunite` crate, which
//! is off by default, as the [JIT spec] describes.
//!
//! The crate holds no code yet. Milestone M17 of the [roadmap], which runs hot code as x86-64
//! machine code, starts it, and milestone M18 adds AArch64.
//!
//! [JIT spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/jit.md
//! [roadmap]: https://github.com/jabbott-iii/Lunite/blob/main/docs/roadmap.md

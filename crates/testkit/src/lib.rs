//! Deterministic mutation testing for the file parsers, on stable Rust.
//! `engineering/fuzzing.md` says how to run it and add a format.
//!
//! A target is a function that takes a file's bytes and ignores the parser's
//! errors. [`run`] feeds it mutated copies of valid seed files and fails when
//! a call panics, takes longer than the timeout, or allocates more than the
//! memory limit. Stack overflows and failed allocations abort the process, so
//! each input is saved under `target/fuzz/` before it runs.

mod archive;
mod mutate;
mod rng;
mod runner;

pub use archive::{Entry, build_zip, lie_about_sizes, mutate_zip, read_zip};
pub use mutate::{mutate_bytes, mutate_text, mutate_xml, nested_xml};
pub use rng::Rng;
pub use runner::{Limits, fixture, run};

/// Declares a quick test, part of the normal run, and an ignored long one
/// for each target. `just fuzz` runs the long ones.
#[macro_export]
macro_rules! fuzz_targets {
    ($($name:ident: $iterations:expr => $campaign:expr;)*) => {
        mod quick {
            #[allow(unused_imports)]
            use super::*;
            $(#[test]
            fn $name() {
                $campaign($crate::Limits::quick($iterations));
            })*
        }
        mod long {
            #[allow(unused_imports)]
            use super::*;
            $(#[test]
            #[ignore = "long run: use `just fuzz`"]
            fn $name() {
                $campaign($crate::Limits::long());
            })*
        }
    };
}

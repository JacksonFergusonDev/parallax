//! Runs a target over mutated inputs and reports how it fails.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once, mpsc};
use std::time::{Duration, Instant};

use peak_alloc::PeakAlloc;

use crate::Rng;

#[global_allocator]
static HEAP: PeakAlloc = PeakAlloc;

const DEFAULT_SEED: u64 = 0x5EED;
const LONG_ITERATIONS: u64 = 100_000;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub iterations: u64,
    pub seed: u64,
    /// How long one input may take before it counts as a hang.
    pub timeout: Duration,
    /// How far the heap may grow while one input runs. Tests in the same
    /// binary share the heap, so this is generous.
    pub memory: usize,
}

fn setting(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

impl Limits {
    /// Fixed, so every run of the normal tests does the same work.
    pub fn quick(iterations: u64) -> Self {
        Self {
            iterations,
            seed: DEFAULT_SEED,
            timeout: Duration::from_secs(20),
            memory: 1 << 30,
        }
    }

    /// `PARALLAX_FUZZ_ITERS`, `PARALLAX_FUZZ_SEED`,
    /// `PARALLAX_FUZZ_TIMEOUT_MS`, `PARALLAX_FUZZ_MEMORY_MB` and
    /// `PARALLAX_FUZZ_SECONDS` (which stops a target early) override these.
    pub fn long() -> Self {
        Self {
            iterations: setting("PARALLAX_FUZZ_ITERS").unwrap_or(LONG_ITERATIONS),
            seed: setting("PARALLAX_FUZZ_SEED").unwrap_or(DEFAULT_SEED),
            timeout: Duration::from_millis(setting("PARALLAX_FUZZ_TIMEOUT_MS").unwrap_or(10_000)),
            memory: setting("PARALLAX_FUZZ_MEMORY_MB")
                .and_then(|mb| usize::try_from(mb << 20).ok())
                .unwrap_or(1 << 30),
        }
    }
}

/// A file under the repository's `tests/fixtures`.
pub fn fixture(path: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn output_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fuzz")
}

thread_local! {
    static PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn record_panics() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if std::thread::current().name() == Some("fuzz-worker") {
                let message = info
                    .payload()
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| info.payload().downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                let at = info.location().map_or_default(ToString::to_string);
                PANIC.set(Some(format!("panic at {at}: {message:.200}")));
            } else {
                default(info);
            }
        }));
    });
}

type Target = Arc<dyn Fn(&[u8]) + Send + Sync>;

struct Worker {
    inputs: mpsc::Sender<Vec<u8>>,
    results: mpsc::Receiver<Option<String>>,
}

impl Worker {
    fn new(target: Target) -> Self {
        let (inputs, received) = mpsc::channel::<Vec<u8>>();
        let (sent, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("fuzz-worker".to_owned())
            // What a thread gets by default, so deep recursion fails here too.
            .stack_size(2 << 20)
            .spawn(move || {
                for input in received {
                    let outcome = panic::catch_unwind(AssertUnwindSafe(|| target(&input)));
                    let failure = outcome.err().map(|_| PANIC.take().unwrap_or_default());
                    if sent.send(failure).is_err() {
                        break;
                    }
                }
            })
            .expect("starting a thread");
        Self { inputs, results }
    }
}

/// Feeds `target` the seeds and then inputs from `generate`, and panics with
/// every distinct failure.
pub fn run(
    name: &str,
    limits: Limits,
    seeds: &[Vec<u8>],
    mut generate: impl FnMut(&mut Rng) -> Vec<u8>,
    target: impl Fn(&[u8]) + Send + Sync + 'static,
) {
    record_panics();
    let dir = output_dir();
    std::fs::create_dir_all(&dir).expect("creating target/fuzz");
    let last = dir.join(format!("{name}-{}.last", std::process::id()));
    let target: Target = Arc::new(target);
    let mut worker = Worker::new(Arc::clone(&target));
    let mut rng = Rng::new(limits.seed);
    let mut failures: BTreeMap<String, (u64, PathBuf)> = BTreeMap::new();
    let budget = setting("PARALLAX_FUZZ_SECONDS").map(Duration::from_secs);
    let started = Instant::now();
    let mut done = 0;

    // `PARALLAX_FUZZ_REPLAY` runs one saved input instead.
    let replay = std::env::var_os("PARALLAX_FUZZ_REPLAY")
        .map(|path| std::fs::read(path).expect("reading the input to replay"));
    let total = if replay.is_some() {
        1
    } else {
        limits.iterations.saturating_add(seeds.len() as u64)
    };
    for i in 0..total {
        let seed = usize::try_from(i)
            .ok()
            .and_then(|i| seeds.get(i))
            .filter(|_| replay.is_none());
        if replay.is_none() && seed.is_none() && budget.is_some_and(|b| started.elapsed() > b) {
            break;
        }
        let input = replay
            .clone()
            .or_else(|| seed.cloned())
            .unwrap_or_else(|| generate(&mut rng));
        std::fs::write(&last, &input).expect("saving the input");
        let before = HEAP.current_usage();
        HEAP.reset_peak_usage();
        worker.inputs.send(input.clone()).expect("the worker is up");
        let failure = if let Ok(failure) = worker.results.recv_timeout(limits.timeout) {
            failure
        } else {
            // The thread can't be stopped; leave it and start another.
            worker = Worker::new(Arc::clone(&target));
            Some(format!("hang: still running after {:?}", limits.timeout))
        };
        let grew = HEAP.peak_usage().saturating_sub(before);
        let failure = failure.or_else(|| {
            (grew > limits.memory).then(|| format!("memory: more than {} MB", limits.memory >> 20))
        });
        done += 1;
        if let Some(failure) = failure {
            assert!(seed.is_none(), "{name}: a valid seed failed: {failure}");
            let next = failures.len();
            let entry = failures.entry(failure).or_insert_with_key(|_| {
                let path = dir.join(format!("{name}-{next}.bin"));
                std::fs::write(&path, &input).expect("saving a failing input");
                (0, path)
            });
            entry.0 += 1;
            if failures.len() >= 20 {
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&last);
    println!(
        "fuzz {name}: {done} inputs, seed {}, {} distinct failures, {:.1?}",
        limits.seed,
        failures.len(),
        started.elapsed()
    );
    let report: Vec<String> = failures
        .iter()
        .map(|(failure, (count, path))| {
            format!("{failure}\n  {count} times, e.g. {}", path.display())
        })
        .collect();
    assert!(report.is_empty(), "{name}:\n{}", report.join("\n"));
}

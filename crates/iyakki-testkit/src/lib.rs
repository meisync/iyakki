//! Test support that removes the usual causes of flaky tests (owner order 2026-11-18: "add smartness to the tests and make them pass always").
//!
//! The class of flake and its cure:
//! * a test and another test touch the same process-wide thing (input state, environment, current folder, the cluster, a fixed port,
//!   the audio mixer, the clock): hold a NAMED LOCK ([`lock`]) for the short critical section; it works across threads and across test
//!   processes (an `flock` on a file under `/tmp`), has a timeout, and names the holder when it times out;
//! * two tests get the same port, or a "nothing listens" port is taken by another test: [`port`] reserves a port until the test takes
//!   it, [`closed_port`] hands out a port nobody else of this machine can claim;
//! * a test waits a fixed time (`sleep(50ms)`, `for _ in 0..600`) for something in the background: [`wait_until`] polls against a generous WALL-CLOCK
//!   budget and says the last state it saw when the budget ends;
//! * a stub child lives for a fixed time (`sleep 2`) and the test is slower than that: [`GatedChild`] lives until the test lets it go;
//! * a test needs a tool that may be missing (sshd, node, python3): [`require_or_skip`] FAILS it loudly unless `IYAKKI_ALLOW_SKIP=1` is set; a quiet `SKIP` and a green `ok` hide the gap;
//! * a test asserts "took less than X ms": assert behaviour; where speed is the point inject a [`ManualClock`].
//!
//! The rules every test follows, and the part of the kit that keeps each (docs/development/TEST-FRAMEWORK.md):
//! 1. no hang, no deadlock: [`run`] gives every test a budget and a [`watchdog`] report; [`sync::OrderedMutex`] refuses a wrong lock order;
//! 2. no loop with a sleep: [`sync::Watch`], [`sync::Signal`], [`sync::Counter`] wake on the producer's change; [`TestClock`] is virtual time;
//! 3. no shared disk resource: [`root::TestRoot`] per test, listeners on port 0, [`EnvGuard`], [`build::build_once`];
//! 4. less mocking: [`fixture`] boots the real code on the private root, [`audit::AuditTape`] records what it did;
//! 5. more: [`rng::TestRng`] with a replayable seed, the stress mode of [`run`], the failure report, the account of leaked threads, child
//!    processes, ports and files, [`scenario`] for device tests, [`template::Template`] for cheap fixtures; Linux and macOS.
//!
//! Nothing here is shipped: add the crate as a `[dev-dependencies]` entry only.

pub mod audit;
pub mod build;
pub mod clock;
pub mod fixture;
pub mod gate;
pub mod lock;
pub mod os;
pub mod ports;
mod reg;
pub mod realsvc;
pub mod rng;
pub mod root;
pub mod run;
pub mod scenario;
pub mod skip;
pub mod sync;
pub mod template;
pub mod wait;
pub mod watchdog;

pub use audit::{AuditEvent, AuditTape};
pub use build::{build_once, build_shared, wasm_guest};
pub use clock::{ManualClock, Pace, RealPace, TestClock};
#[cfg(unix)]
pub use clock::thread_cpu_time;
pub use fixture::{Boot, Fixture, FixtureEnv};
pub use gate::{wait_gate_snippet, ChildGuard, GatedChild};
pub use lock::{lock, lock_timeout, names, process_lock, EnvGuard, Lock, ProcessLock};
pub use realsvc::{Prometheus, PyHttp};
pub use ports::{closed_port, port, Port};
pub use reg::note;
pub use rng::TestRng;
pub use root::TestRoot;
pub use run::{run, run_with, try_run, Config, TestCx};
pub use scenario::{Device, Scenario};
pub use skip::require_or_skip;
pub use sync::{Counter, OrderedMutex, Signal, Watch};
pub use template::Template;
pub use wait::{wait_for_file, wait_for_line, wait_for_state, wait_until, BUDGET};

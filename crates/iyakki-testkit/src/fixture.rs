//! Real components, not mocks (docs/development/TEST-FRAMEWORK.md, rule 4). A fixture boots the REAL code of a layer on the private root
//! of the test, with the test's virtual clock, a boot id of its own and the audit tape, and hands the test the real object. The kit owns
//! the frame (the folders, the clock, the tape, the template copy); each layer says how it boots by implementing [`Boot`] next to its own
//! code (`iyakki_agent::testfix::RealCore` boots the agent's services and the core handle). The kit never depends on a product crate.
//!
//! Fakes are allowed only at the true edge: hardware, the network to the outside, a speech or model engine, another machine. Everything
//! between the test and that edge is the real code. `dist/scripts/test-ratchets.py` counts the `Fake*`/`Mock*`/`Stub*` types in test code.

use crate::run::TestCx;
use crate::template::Template;
use std::path::PathBuf;

/// What a layer is given to boot on.
#[derive(Clone, Debug)]
pub struct FixtureEnv {
    /// The data folder of the core (`<root>/data`), empty or a copy of a template.
    pub data: PathBuf,
    /// The home folders (`<root>/home`).
    pub home: PathBuf,
    /// A folder for sockets (`<root>/run`: short enough for Unix socket paths).
    pub run: PathBuf,
    /// The clock the core must read.
    pub clock: crate::TestClock,
    /// The tape the core's audit lines go to.
    pub audit: crate::audit::AuditTape,
    /// The boot id of this fixture: the same for the life of the test, another one in every test (so "this boot" is the test's own; the
    /// real id of the machine is not read, and the tests run the same on an operating system that has none).
    pub boot_id: String,
    /// The seed of the run.
    pub seed: u64,
}

/// How a layer boots its real code on a fixture.
pub trait Boot {
    /// The real object the test drives.
    type Core;
    /// Boot on `env`. `Err` is the failure in words.
    fn boot(env: &FixtureEnv) -> Result<Self::Core, String>;
}

/// A booted layer.
pub struct Fixture<C> {
    pub core: C,
    pub env: FixtureEnv,
}

/// The frame of a fixture on the test's private root (folders made, nothing booted): for a layer that boots by hand.
pub fn env(cx: &TestCx) -> FixtureEnv {
    FixtureEnv { data: cx.root().dir("data"), home: cx.root().dir("home"), run: cx.root().dir("run"), clock: cx.clock().clone(), audit: cx.audit().clone(), boot_id: format!("kit-boot-{:016x}", cx.seed()), seed: cx.seed() }
}

/// Boots the layer `B` on an empty data folder.
pub fn boot<B: Boot>(cx: &TestCx) -> Fixture<B::Core> {
    let env = env(cx);
    match B::boot(&env) {
        Ok(core) => Fixture { core, env },
        Err(e) => panic!("testkit fixture: the boot failed: {e}"),
    }
}

/// Boots the layer `B` on a copy of `template` (accounts and settings prepared once per test program: a booted fixture in milliseconds).
pub fn boot_from<B: Boot>(cx: &TestCx, template: &Template) -> Fixture<B::Core> {
    let env = env(cx);
    template.copy_into(&env.data);
    match B::boot(&env) {
        Ok(core) => Fixture { core, env },
        Err(e) => panic!("testkit fixture: the boot on the template failed: {e}"),
    }
}

impl<C> Fixture<C> {
    /// A "restart" of the layer on the same data folder, clock and boot id (what a live restart of the core is): the old object is
    /// dropped first, then `B` boots again.
    pub fn restart<B: Boot<Core = C>>(self) -> Fixture<C> {
        let Fixture { core, env } = self;
        drop(core);
        match B::boot(&env) {
            Ok(core) => Fixture { core, env },
            Err(e) => panic!("testkit fixture: the restart failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in layer for the kit's own test: it keeps a counter file in the data folder and writes an audit line per boot.
    struct Counting;
    impl Boot for Counting {
        type Core = u32;
        fn boot(env: &FixtureEnv) -> Result<u32, String> {
            let f = env.data.join("boots");
            let n = std::fs::read_to_string(&f).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0) + 1;
            std::fs::write(&f, n.to_string()).map_err(|e| e.to_string())?;
            env.audit.record("core.boot", &format!("boot {n} of {} at {}", env.boot_id, env.clock.now_unix()));
            Ok(n)
        }
    }

    #[test]
    fn a_fixture_boots_on_the_private_root_with_the_tests_clock_tape_and_boot_id_and_restarts_on_the_same_data() {
        crate::run("fixture-selftest", |cx| {
            let t = Template::build("selftest-fixture", |d| std::fs::write(d.join("boots"), "40").unwrap());
            let fx = boot_from::<Counting>(cx, &t);
            assert_eq!(fx.core, 41, "booted on a copy of the template");
            assert!(fx.env.data.starts_with(cx.root().path()) && fx.env.run.starts_with(cx.root().path()));
            cx.clock().advance(std::time::Duration::from_secs(5));
            let fx = fx.restart::<Counting>();
            assert_eq!(fx.core, 42, "the restart found the data of the first boot");
            let boots = cx.audit().events();
            assert_eq!(boots.len(), 2);
            assert!(boots[0].detail.contains(&fx.env.boot_id) && boots[1].detail.contains(&fx.env.boot_id), "one boot id for the life of the test");
            assert_eq!(boots[1].at_ms - boots[0].at_ms, 5_000, "the tape is stamped with the test's clock");
            assert_eq!(boot::<Counting>(cx).core, 43, "the same root again: the fixture owns the folders, the layer owns the data");
        });
    }
}

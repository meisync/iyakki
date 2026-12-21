//! The handles of ONE browser tab (F-SDK-1443). The program `iyakki-ui` draws the screen of the person at the machine with the process-wide handles
//! ([`crate::agent`], [`crate::host`], [`crate::file_scope`]: one-shot cells set at start, over the program's first connection to the core). A browser tab of
//! ANOTHER account has a connection of its own to the core (the core binds "who signed in" to a connection), so the apps drawn for that tab must ask the core
//! over THAT connection. The tab's worker thread enters a [`TabHandles`] with [`enter_tab`]; while it is entered, the three accessors (and the shell's core
//! and services factories of the program) answer the tab's handles. The main screen never enters one and keeps the static handles.
//!
//! The context belongs to the thread: a worker thread an app starts does not inherit it unless it is started with [`inherit`] (a thread that is not asks
//! the program's first connection, which the core refuses for another account: a refusal, never another person's answer).

use std::cell::Cell;
use std::sync::Arc;

/// What one tab asks the core with: its own connection's agent facade, host facts, file scope, services and core handle.
pub struct TabHandles {
    pub agent: Arc<dyn iyakki_agent_api::AgentApi>,
    pub host: Arc<dyn iyakki_core_api::HostFacts>,
    pub file_scope: Arc<dyn iyakki_core_api::FileScope>,
    pub services: Option<Arc<dyn iyakki_agent_api::ServicesHandle>>,
    pub core: Option<Arc<dyn iyakki_core_api::Core>>,
    /// The assistant's runs over the tab's own connection (F-SDK-1443); none: the program's [`crate::chat_runs`].
    pub chat_runs: Option<Arc<dyn iyakki_agent_api::ChatRuns>>,
    /// The account of the tab (the name the core's binding knows), for logs and tests.
    pub account: String,
}

impl TabHandles {
    /// Keep the handles for the rest of the program: the accessors return `&'static` references. One tab's set is a few small objects; what costs
    /// something (the socket) is closed by the owner when the tab ends (`Rpc::close`).
    pub fn leak(self) -> &'static TabHandles {
        Box::leak(Box::new(self))
    }
}

thread_local! {
    static TAB: Cell<Option<&'static TabHandles>> = const { Cell::new(None) };
}

/// The tab this thread draws for, if any.
pub fn current() -> Option<&'static TabHandles> {
    TAB.with(|t| t.get())
}

/// Leaves the tab (back to what the thread had) when dropped.
pub struct TabGuard(Option<&'static TabHandles>);

impl Drop for TabGuard {
    fn drop(&mut self) {
        TAB.with(|t| t.set(self.0));
    }
}

/// From now on, until the guard is dropped, this thread's apps ask the core with `h`.
pub fn enter_tab(h: &'static TabHandles) -> TabGuard {
    TabGuard(TAB.with(|t| t.replace(Some(h))))
}

/// A closure that runs in the tab of the thread that made it (the main screen's, when it made it outside any tab): for a worker thread an app starts.
pub fn inherit<F: FnOnce() + Send + 'static>(f: F) -> impl FnOnce() + Send + 'static {
    let tab = current();
    move || {
        let _g = tab.map(enter_tab);
        f()
    }
}

/// `std::thread::spawn` for a worker of an app: the new thread draws for the same tab as the thread that started it (the main screen's, when that one
/// was outside any tab). The apps start their plain worker threads with this.
pub fn spawn<F, T>(f: F) -> std::thread::JoinHandle<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let tab = current();
    // in a test, a worker answers from the same made-up kernel folders as the thread that started it
    #[cfg(test)]
    let roots = crate::testkit::roots::snapshot();
    std::thread::spawn(move || {
        // owner 2026-12-20: a worker's calls to the core never hold the connection the draw thread needs (`nowait.rs`)
        crate::nowait::worker_started();
        let _g = tab.map(enter_tab);
        #[cfg(test)]
        let _r = roots.map(|(p, s)| crate::testkit::roots::set(p, s));
        f()
    })
}

/// [`spawn`] through `std::thread::Builder`: a named worker, with a stack size of its own when the work needs one (a page layout, a PDF). Gives back
/// the builder's `io::Result`, so a machine that cannot start another thread is told, not panicked (F-SDK-2332).
pub fn spawn_named<F, T>(name: &str, stack_size: Option<usize>, f: F) -> std::io::Result<std::thread::JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let tab = current();
    #[cfg(test)]
    let roots = crate::testkit::roots::snapshot();
    let mut b = std::thread::Builder::new().name(name.to_string());
    if let Some(n) = stack_size {
        b = b.stack_size(n);
    }
    b.spawn(move || {
        crate::nowait::worker_started();
        let _g = tab.map(enter_tab);
        #[cfg(test)]
        let _r = roots.map(|(p, s)| crate::testkit::roots::set(p, s));
        f()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Product(String);
    impl iyakki_core_api::HostFacts for Product {
        fn product_name(&self) -> String {
            self.0.clone()
        }
    }

    fn handles(account: &str, product: &str) -> &'static TabHandles {
        let host: Arc<dyn iyakki_core_api::HostFacts> = Arc::new(Product(product.into()));
        TabHandles { agent: Arc::new(iyakki_agent_api::FakeAgentApi::default()), host, file_scope: Arc::new(iyakki_core_api::NoFileScope), services: None, core: None, chat_runs: None, account: account.into() }.leak()
    }

    #[test]
    fn a_thread_in_a_tab_asks_the_tabs_handles_and_every_other_thread_keeps_the_program_s_own() {
        let (a, b) = (handles("ann", "ann's machine"), handles("gus", "gus's machine"));
        let outside = crate::host().product_name();
        // both threads are inside their tab at the same moment before either one reads (a barrier, not a sleep)
        let both_in = std::sync::Arc::new(std::sync::Barrier::new(2));
        let (w1, w2) = (both_in.clone(), both_in);
        let (t1, t2) = (
            std::thread::spawn(move || {
                let _g = enter_tab(a);
                w1.wait();
                (crate::host().product_name(), current().map(|t| t.account.clone()))
            }),
            std::thread::spawn(move || {
                let _g = enter_tab(b);
                w2.wait();
                (crate::host().product_name(), current().map(|t| t.account.clone()))
            }),
        );
        assert_eq!(t1.join().unwrap(), ("ann's machine".to_string(), Some("ann".to_string())), "no cross-talk");
        assert_eq!(t2.join().unwrap(), ("gus's machine".to_string(), Some("gus".to_string())));
        assert_eq!(crate::host().product_name(), outside, "this thread never entered a tab");
        assert!(current().is_none());
    }

    #[test]
    fn leaving_a_tab_restores_the_previous_one_and_a_thread_an_app_starts_can_inherit_the_tab() {
        let (a, b) = (handles("ann", "ann's machine"), handles("gus", "gus's machine"));
        let _outer = enter_tab(a);
        {
            let _inner = enter_tab(b);
            assert_eq!(crate::host().product_name(), "gus's machine");
        }
        assert_eq!(crate::host().product_name(), "ann's machine", "the guard gave the thread back to the tab it came from");
        let (tx, rx) = std::sync::mpsc::channel();
        let tx2 = tx.clone();
        std::thread::spawn(inherit(move || tx.send(crate::host().product_name()).unwrap()));
        std::thread::spawn(move || tx2.send(format!("plain: {}", crate::host().product_name())).unwrap());
        let mut got = vec![rx.recv().unwrap(), rx.recv().unwrap()];
        got.sort();
        assert!(got.contains(&"ann's machine".to_string()), "the worker that inherited asks the tab's handles: {got:?}");
        assert!(got.iter().any(|g| g.starts_with("plain: ") && !g.contains("ann")), "a plain thread does not: {got:?}");
    }

    #[test]
    fn a_job_of_the_list_tiles_started_in_a_tab_draws_for_that_tab_though_its_thread_is_made_below_the_apps() {
        crate::register_job_wrap();
        let a = handles("ann", "ann's machine");
        let _g = enter_tab(a);
        let job = iyakki_uikit::tilekit::Job::spawn(|| (crate::host().product_name(), current().map(|t| t.account.clone())));
        let got = loop {
            if let Some(v) = job.take() {
                break v;
            }
            std::thread::yield_now();
        };
        assert_eq!(got, ("ann's machine".to_string(), Some("ann".to_string())));
    }

    #[test]
    fn a_named_worker_keeps_its_name_and_the_tab_and_a_worker_it_starts_keeps_it_too() {
        let a = handles("ann", "ann's machine");
        let _g = enter_tab(a);
        let (tx, rx) = std::sync::mpsc::channel();
        let h = spawn_named("iyakki-test-named", Some(1 << 20), move || {
            let name = std::thread::current().name().map(str::to_string);
            let tx2 = tx.clone();
            // a worker of a worker is still in the tab
            let inner = spawn_named("iyakki-test-inner", None, move || tx2.send(crate::host().product_name()).unwrap()).unwrap();
            inner.join().unwrap();
            tx.send(format!("name: {}", name.unwrap_or_default())).unwrap();
            crate::host().product_name()
        })
        .unwrap();
        assert_eq!(h.join().unwrap(), "ann's machine", "a named worker asks the tab's handles");
        let mut got = vec![rx.recv().unwrap(), rx.recv().unwrap()];
        got.sort();
        assert_eq!(got, vec!["ann's machine".to_string(), "name: iyakki-test-named".to_string()]);
    }

    /// A runs table that only says which tab made it (no run is ever started: the test asks which table the accessor answers).
    struct Marked(&'static str);
    impl iyakki_agent_api::ChatRuns for Marked {
        fn start(&self, _req: iyakki_agent_api::RunRequest) -> Result<String, String> {
            Err(self.0.to_string())
        }
        fn poll(&self, _u: &str, _r: &str) -> Vec<iyakki_shared::agent::RunEvent> {
            Vec::new()
        }
        fn is_done(&self, _u: &str, _r: &str) -> bool {
            true
        }
        fn decide(&self, _u: &str, _r: &str, _c: &str, _v: iyakki_shared::agent::Verdict) -> Result<(), String> {
            Ok(())
        }
        fn cancel(&self, _u: &str, _r: &str) -> Result<(), String> {
            Ok(())
        }
        fn pause(&self, _u: &str, _r: &str) -> Result<(), String> {
            Ok(())
        }
        fn forget(&self, _u: &str, _r: &str) {}
    }

    /// F-SDK-1443: the chat's runs of a tab of another account are that tab's connection's runs, not the program's first connection's.
    #[test]
    fn the_chat_runs_of_a_thread_in_a_tab_are_the_tabs_own_and_a_tab_with_none_asks_the_program() {
        let host: Arc<dyn iyakki_core_api::HostFacts> = Arc::new(Product("m".into()));
        let mk = |runs: Option<Arc<dyn iyakki_agent_api::ChatRuns>>| {
            TabHandles { agent: Arc::new(iyakki_agent_api::FakeAgentApi::default()), host: host.clone(), file_scope: Arc::new(iyakki_core_api::NoFileScope), services: None, core: None, chat_runs: runs, account: "gus".into() }.leak()
        };
        let ask = || crate::chat_runs().map(|r| r.start(iyakki_agent_api::RunRequest::default()).unwrap_err());
        let outside = ask();
        {
            let _g = enter_tab(mk(Some(Arc::new(Marked("gus's runs")))));
            assert_eq!(ask(), Some("gus's runs".to_string()), "the tab's own table answers");
        }
        assert_eq!(ask(), outside, "outside the tab the program's table (or none) answers again");
        let _g = enter_tab(mk(None));
        assert_eq!(ask(), outside, "a tab with no table of its own keeps the program's");
    }
}

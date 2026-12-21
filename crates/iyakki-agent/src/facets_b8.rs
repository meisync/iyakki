//! The real implementation of `iyakki_agent_api::facets_b8` (F-SPLIT-03, lane alpha.6/split-e).

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::{DirectLinkB8, ServicesB8};
use iyakki_shared::directlink::engine::{EnvEngine, LinkEngine};
use iyakki_shared::directlink::Env;
use iyakki_shared::jobs::Job;
use iyakki_shared::quickinstall::{Launch, RegistryArgs};

use crate::services::Services;

/// The program that runs an installer job is the CORE: a caller in the UI program (`iyakki-ui`, which has no `quick-install` command) names its own program
/// as `launch.exe`, and the core swaps in itself; any other program (a test's stand-in, the core already) is kept.
pub(crate) fn launch_for_the_core(l: &Launch, core_exe: &Path) -> Launch {
    let ui = l.exe.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("iyakki-ui"));
    if ui {
        Launch { exe: core_exe.to_path_buf(), data: l.data.clone() }
    } else {
        l.clone()
    }
}

impl ServicesB8 for Services {
    fn qi_start_registry(&self, owner: &str, a: &RegistryArgs, k3s_present: bool, launch: &Launch) -> Result<Vec<Job>, String> {
        let launch = &match std::env::current_exe() {
            Ok(core) => launch_for_the_core(launch, &core),
            Err(_) => launch.clone(),
        };
        crate::quickinstall::start_registry(&self.jobs, owner, a, k3s_present, launch)
    }
}

/// The real direct-link machine.
pub struct RealDirectLinkB8;

impl DirectLinkB8 for RealDirectLinkB8 {
    fn real_env(&self, data: &Path, home: &Path) -> Option<Arc<dyn Env>> {
        Some(Arc::new(crate::directlink::real::RealEnv::new(data, home)))
    }
    /// The core's own engine over its own environment: the served form hands exactly this to the UI program's calls.
    fn engine(&self, data: &Path, home: &Path) -> Option<Arc<dyn LinkEngine>> {
        self.real_env(data, home).map(|e| Arc::new(EnvEngine::new(e)) as Arc<dyn LinkEngine>)
    }
}

impl iyakki_agent_api::AgentFacetsB8 for crate::AgentApiImpl {
    fn direct_link_b8(&self) -> &dyn DirectLinkB8 {
        &RealDirectLinkB8
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;
    use std::path::PathBuf;

    // KI-41000 (written before the fix): the registry job asked for by the UI program ran `iyakki-ui quick-install registry` and printed that program's usage line.
    #[test]
    fn a_registry_job_asked_for_by_the_ui_program_runs_with_the_core_and_any_other_program_is_kept() {
        let data = PathBuf::from("/data");
        let core = PathBuf::from("/run/iyakki/live/core-1/iyakki");
        let from_ui = Launch { exe: "/usr/bin/iyakki-ui".into(), data: data.clone() };
        let got = launch_for_the_core(&from_ui, &core);
        assert_eq!((got.exe, got.data), (core.clone(), data.clone()));
        let live_ui = Launch { exe: "/run/iyakki/live/ui-9/iyakki-ui".into(), data: data.clone() };
        assert_eq!(launch_for_the_core(&live_ui, &core).exe, core);
        let stand_in = Launch { exe: "/tmp/fake-iyakki.sh".into(), data: data.clone() };
        assert_eq!(launch_for_the_core(&stand_in, &core).exe, stand_in.exe);
        let the_core = Launch { exe: "/usr/bin/iyakki".into(), data };
        assert_eq!(launch_for_the_core(&the_core, &core).exe, the_core.exe);
    }
}

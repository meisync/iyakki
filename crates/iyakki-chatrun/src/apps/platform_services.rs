//! The platform services of one signed-in person (the PLATFORM panel's drawing stays in the apps; moved with F-SDK-1483).

use std::sync::Arc;

use iyakki_agent_api::PlatformApi;
use iyakki_shared::devcluster;

/// The platform of one signed-in person for the shell: the executor and cluster places of the host (a fake in tests).
pub fn platform_for(cx: &super::RunCx, run: Arc<dyn iyakki_shared::wsexec::Runner>, env: devcluster::Env) -> Arc<dyn PlatformApi> {
    let audit = cx.audit.clone();
    let user = cx.session.user.clone();
    let tmp = cx.agent.kubeprofiles_temp_dir().unwrap_or_else(std::env::temp_dir);
    let u2 = user.clone();
    cx.services.platform_with(&user, run, env, Arc::new(move |a, d| audit.record(&u2, a, d)), tmp)
}



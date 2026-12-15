//! The person's remote files manager for the assistant's tools and the REMOTE FILES tile (the tile's adapter stays in the apps; moved with F-SDK-1483).

use std::path::PathBuf;
use std::sync::Arc;

use iyakki_agent_api::RemoteKit;

use super::RunCx;

/// The person's manager (the core's `RemoteKit`): their vault for passwords and keys, their file rules for the paths on this computer.
pub fn manager_for(cx: &RunCx) -> Arc<dyn RemoteKit> {
    let (user, policy, data) = (cx.session.user.clone(), cx.session.policy.clone(), cx.data_dir().to_path_buf());
    let core = cx.core.clone();
    let home = core.file_scope().roots(&policy, &user, &data).home;
    let downloads = home.join("Downloads");
    let _ = std::fs::create_dir_all(&downloads);
    let (p2, u2, d2) = (policy.clone(), user.clone(), data.clone());
    let local: Arc<dyn Fn(&str, bool) -> Result<PathBuf, String> + Send + Sync> = Arc::new(move |text: &str, write: bool| {
        let roots = core.file_scope().roots(&p2, &u2, &d2);
        let expanded = PathBuf::from(roots.expand(text));
        let path = if expanded.is_absolute() { expanded } else { roots.home.join(expanded) };
        if write {
            let name = path.file_name().ok_or("that path has no file name")?.to_owned();
            let parent = std::fs::canonicalize(path.parent().ok_or("that path has no folder")?).map_err(|_| "that folder does not exist or is not allowed".to_string())?;
            let real = parent.join(name);
            if roots.contains(&parent) && roots.write_ok(&p2, &u2, &real) { Ok(real) } else { Err("outside the folders your account may write to".to_string()) }
        } else {
            let real = std::fs::canonicalize(&path).map_err(|_| "not found, or not allowed".to_string())?;
            if roots.read_ok(&p2, &u2, &real) { Ok(real) } else { Err("outside the folders your account may read".to_string()) }
        }
    });
    let audit = cx.audit.clone();
    let who = user.clone();
    cx.services.remote_kit(&user, &data, &downloads.to_string_lossy(), local, Arc::new(move |e, d| audit.record(&who, e, d)))
}

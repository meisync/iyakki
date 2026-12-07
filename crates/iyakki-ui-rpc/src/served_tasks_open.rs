//! `TasksFacet::open_for` over the UI socket, served by hand (F-IDE-94; listed in `dist/split/rpc-manual.txt`).
//!
//! WHAT: the screen asks for the task manager of a workspace. WHY BY HAND: the manager is the core's and outlives the connection
//! (`iyakki_agent::work_hub`), one per person and folder, so WHO asks decides whose runs the handle reaches. The account is the one signed in on
//! the connection; the name the screen sends is not believed (the rule of `served_work.rs`). Nobody signed in: no manager.
//! HOW TO REMOVE: delete this file, its `mod` line in lib.rs, its `pub(crate) use` in served_apps.rs and the line in rpc-manual.txt, then run
//! `dist/split/gen_rpc.py` (the generated call comes back).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_agent_api::{TaskMgr, TasksFacet};
use serde_json::{json, Value};

use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, RemoteTaskMgr, RemoteTasksFacet};

/// The program's end: the same call as before; the name travels for the core's log only.
#[allow(non_snake_case)]
pub(crate) fn c_TasksFacet_open_for(s: &RemoteTasksFacet, user: &str, root: &Path, features: &Path) -> Option<Arc<dyn TaskMgr>> {
    match s.rpc.call::<Option<u64>>("TasksFacet", s.obj, "open_for", json!([user, root, features])) {
        Ok(Some(id)) => Some(Arc::new(RemoteTaskMgr::new(s.rpc.clone(), id))),
        _ => None,
    }
}

/// The core's end: the manager of the CONNECTION's account for that folder.
#[allow(non_snake_case)]
pub(crate) fn s_TasksFacet_open_for(t: &Arc<dyn TasksFacet>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let (_named, root, features): (String, PathBuf, PathBuf) = de(a)?;
    let Ok(me) = acting(reg) else {
        return ser(&None::<u64>);
    };
    ser(&t.open_for(&me, &root, &features).map(|h| reg.add(Obj::TaskMgr(h))))
}

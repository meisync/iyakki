//! Types moved out of `iyakki_agent::gitworktools` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



pub const PROMPT_RULE: &str = "\nGIT AND WORKSPACES: git_clone_repo copies a repository into the person's Repositories folder (`submodules`: true also clones its submodules; leave it out unless asked). It asks every time and takes an https:// address only; for a private repository the person's saved Git connection for that host is used by itself, so never ask for or send a token or password (if there is none, tell the person to add a connection in the Git tile). git_clones_list shows the clones on this computer. ide_workspace_add registers a folder as an AI IDE workspace (once, it asks); ide_workspace_list shows them. For a clone on this computer (name from git_clones_list): git_status, git_log and git_diff read it freely; git_stage, git_unstage and git_commit change it and ask every time with the files and the message on the card (never put a secret in a message). git_push_work checks the committed work in: it pushes the checked out branch of a clone to its origin only, and only a branch named split/, task/, feat/, fix/ or work/ (never main, master or release/*, never a force, never tags); name just the clone, never a remote or an address; it asks every time with the host, the branch, the commit count and the key on the card, and a host key the person has not trusted is refused (the person trusts a host in the Git tile). A workspace can hold several clones (from one or more remotes, also the same remote on two branches): ws_clones_list, ws_clone_status and ws_clone_for_path read them freely (a workspace without a list is one clone at its root); ws_clone_add, ws_clone_update (fetch or pull) and ws_clone_remove (the files stay unless delete_files is true) ask every time; never put a token or password in an address. After a clone, read the deployment documents with read_file and use cluster_status and cluster_start for the cluster.";

use std::path::{Path, PathBuf};

use iyakki_sec::policy::{App, Policy};

/// Whether this account is offered the tools at all (the Git tile and the AI IDE are apps of the role).
pub fn offered(p: &Policy) -> bool {
    p.allows_app(App::Git) || p.allows_app(App::Ide)
}

/// `/home/<user>/Repositories`, or the account's folder under the data folder when it has no home to write in; the second value is the
/// folder the jobs' write check must also allow. The Git tile and these tools clone into the same place.
pub fn default_repos_root(data_dir: &Path, user: &str, policy: &Policy) -> (PathBuf, Option<PathBuf>) {
    let home = PathBuf::from(format!("/home/{user}/Repositories"));
    let fb = data_dir.join("repositories").join(user);
    let usable = policy.allows_write(user, &home.to_string_lossy()) && home.parent().is_some_and(|p| p.is_dir());
    if usable { (home, None) } else { (fb.clone(), Some(fb)) }
}

//! Who may do what is the core's to say, never the UI's (D-SEC1-VOUCH, alpha.7 SEC1; the same rule as D-SPLIT-03-POLICY, kept in one place).
//!
//! A served call may carry an argument that CLAIMS a right: a policy, a role, a session, an "is administrator" flag, the list of administrators,
//! the "may keep own / shared skills" flags. The UI program is a different process, so every one of those is only a claim. Before a call is
//! dispatched, [`vouch`] looks the call up in [`RULES`], takes the NAME of the account the call is about, reads that account from the core's own
//! accounts and writes the core's reading over the claim. A name the core does not know is refused and the call never runs. What the UI
//! sent in those places is never read by anything.
//!
//! Since alpha.8 (SEC3, `served_login.rs`) the account the call names is also held to the account signed in on the connection, the shared-scope
//! flags come from that account, and `approved` is a core-issued one-time ticket.
//!
//! The table is the one reviewed list. `served_auth_audit.rs` (tests) walks every served method and fails when a method takes an
//! authority-carrying argument that is neither in this table nor in the reviewed allow-list, so a new method cannot reopen the hole.

use serde_json::Value;

use crate::served::NOT_SERVED;
use crate::Registry;

/// What the core writes in place of an argument (the index counts the call's arguments, `self` not included).
pub(crate) enum Claim {
    /// A `Policy`: the account's own, resolved from its role and overrides.
    Policy(usize),
    /// A `Role`: the account's own.
    Role(usize),
    /// An "is this person an administrator" flag: true when the account's policy may manage the settings (what the shell sends).
    Admin(usize),
    /// A list of the names of the administrators: every account whose policy may manage the settings.
    Admins(usize),
    /// An accounts `Session` (user, role, policy): rebuilt from the account the session NAMES; the role and policy in it are dropped.
    Session(usize),
    /// The `can_shared` / `can_own` flags of a skill or package call. The scope (a `Scope` at argument `scope`, or its `scope` field when
    /// `field` is set) names the owner of a personal scope; for it `can_own` is the account's `skills` right. The shared scope names nobody: see
    /// `ALLOWED` (D-SEC1-SHARED).
    ScopeFlags { scope: usize, field: Option<&'static str>, shared: usize, own: usize },
    /// The call changes the machine's software or its sources: only an administrator may make it. The account is the one signed in on the
    /// connection (`served_login::gate`) and, when the call names one (`user`), that name too (H2, security review 2026-12-09).
    NeedAdmin,
}

/// The refusal for a person who is not an administrator.
pub(crate) const NOT_ADMIN: &str = "Only an administrator can change the system software.";

/// One served call that carries a claim: the trait, the method, where the account's name is (None: the name is inside the claim, or none is
/// needed) and the claims the core overwrites.
pub(crate) struct Rule {
    pub iface: &'static str,
    pub method: &'static str,
    pub user: Option<usize>,
    pub claims: &'static [Claim],
}

const fn rule(iface: &'static str, method: &'static str, user: Option<usize>, claims: &'static [Claim]) -> Rule {
    Rule { iface, method, user, claims }
}

/// Every served call whose arguments claim a right, with what the core puts instead.
pub(crate) const RULES: &[Rule] = &[
    // the file rules and the person's own library (ServicesHandle)
    rule("ServicesHandle", "scope_check_read", Some(1), &[Claim::Policy(0)]),
    rule("ServicesHandle", "scope_check_write", Some(1), &[Claim::Policy(0)]),
    rule("ServicesHandle", "scope_roots", Some(1), &[Claim::Policy(0)]),
    rule("ServicesHandle", "scope_roots_with_home", Some(1), &[Claim::Policy(0)]),
    rule("ServicesHandle", "rag_refresh_tick", Some(0), &[Claim::Policy(1)]),
    // sign-in and sign-out: whether the person is an administrator is the account's, not the UI's word
    rule("ServicesHandle", "on_login", Some(0), &[Claim::Admin(2)]),
    rule("ServicesHandle", "on_logout", Some(0), &[Claim::Admin(1)]),
    rule("ServicesHandle", "on_resume", Some(0), &[Claim::Admin(1)]),
    rule("ServicesHandle", "sharing_notice_tick", Some(0), &[Claim::Admin(1)]),
    rule("ServicesFacetB3", "computer_announce", None, &[Claim::Admins(0)]),
    // the VPN and SSH tunnel managers of a person: the name is the bound account's (KI-3971)
    rule("ServicesFacetB3", "vpn_manager", Some(0), &[]),
    rule("ServicesFacetB3", "wizard_backend", Some(0), &[]),
    rule("ServicesFacetB4", "ssh_tunnels", Some(0), &[]),
    // My IYAKKI of a person (KI-24700): the name is the bound account's; the core builds the rest from its own state
    rule("ServicesFacetB4", "voice_assistant_model", Some(0), &[]),
    rule("ServicesFacetB4", "voice_assistant_start", Some(0), &[]),
    // the CLI tile's saved connections, host keys and keys of one person: the name is held to the account signed in on the connection
    rule("ServicesHandle", "ssh_host", Some(0), &[]),
    // the kubectl prompt of the K8S tile and the read-only shares of volume folders (F-K8S-33, F-SHARE-15): the account is held to the one signed in and
    // the policy (administrators only) is the core's reading of it
    rule("ServicesFacetB3", "kube_prompt", Some(1), &[Claim::Policy(0)]),
    rule("ServicesFacetB3", "kube_prompt_answer", Some(1), &[Claim::Policy(0)]),
    rule("ServicesFacetB3", "kube_share_start", Some(1), &[Claim::Policy(0)]),
    rule("ServicesFacetB3", "kube_share_stop", Some(1), &[Claim::Policy(0)]),
    // developer mode: the answer to a paired computer's question for shell access, and the switch-off time, are the signed-in account's own rights
    rule("DevModeFacet", "extend", Some(0), &[Claim::Policy(1)]),
    // a pairing offer is the administrator's: the served layer refuses a guest itself, whatever the facet behind it or the image profile does
    rule("DevModeFacet", "mobile_offer", Some(0), &[Claim::Policy(1), Claim::NeedAdmin]),
    rule("DevModeFacet", "shell_approve", Some(0), &[Claim::Policy(1)]),
    rule("DevModeFacet", "shell_auto_on", Some(0), &[Claim::Policy(1)]),
    rule("DevModeFacet", "shell_deny", Some(0), &[Claim::Policy(1)]),
    // the Developer mode page (F-SDK-720): every change names the account (held to the one signed in); the policy is the core's reading of it
    rule("DevModeSwitch", "enable", Some(0), &[Claim::Policy(1)]),
    rule("DevModeSwitch", "extend", Some(0), &[Claim::Policy(1)]),
    rule("DevModeSwitch", "disable", Some(0), &[Claim::Policy(1)]),
    rule("DevModePairing", "start_pairing", Some(0), &[Claim::Policy(1)]),
    rule("DevModePairing", "remove_pairing", Some(0), &[Claim::Policy(1)]),
    rule("DevModePairing", "set_pairing_os_dev", Some(0), &[Claim::Policy(1)]),
    rule("DevModePairing", "set_pairing_lifetime", Some(0), &[Claim::Policy(1)]),
    rule("DevModePairing", "grant_diagnostic", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_scope", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_pairing_scope", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_api_scope", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_core_scope", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_core_enabled", Some(0), &[Claim::Policy(1)]),
    rule("DevModeScopes", "set_secret_class", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "trusted_on", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "trusted_off", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "shell_approve", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "shell_deny", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "shell_end", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "shell_auto_on", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "shell_auto_off", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "restart_grant_on", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "restart_grant_persist", Some(0), &[Claim::Policy(1)]),
    rule("DevModeTrust", "restart_grant_off", Some(0), &[Claim::Policy(1)]),
    rule("DevModeRelay", "set_relay_enabled", Some(0), &[Claim::Policy(1)]),
    rule("DevModeRelay", "set_relay_pin", Some(0), &[Claim::Policy(1)]),
    rule("DevModeRelay", "set_network_wide", Some(0), &[Claim::Policy(1)]),
    rule("DevModeRelay", "allow_peer", Some(0), &[Claim::Policy(1)]),
    rule("DevModeRelay", "allow_pairing_through_firewall", Some(0), &[Claim::Policy(1)]),
    // the core's firewall (F-SPLIT-10): a change names the person, held to the one signed in; the core then asks that the person is an administrator
    rule("CoreFirewall", "propose", Some(0), &[]),
    rule("CoreFirewall", "keep", Some(0), &[]),
    rule("CoreFirewall", "revert", Some(0), &[]),
    rule("CoreFirewall", "disable_now", Some(0), &[]),
    rule("CoreFirewall", "refresh_dns", Some(0), &[]),
    rule("CoreFirewall", "clear_blocked", Some(0), &[]),
    // the shared folders (F-SPLIT-10): every call names the person (held to the one signed in); the manager is built in the core from that account
    rule("CoreShares", "list", Some(0), &[]),
    rule("CoreShares", "get", Some(0), &[]),
    rule("CoreShares", "create", Some(0), &[]),
    rule("CoreShares", "update", Some(0), &[]),
    rule("CoreShares", "delete", Some(0), &[]),
    rule("CoreShares", "start", Some(0), &[]),
    rule("CoreShares", "stop", Some(0), &[]),
    rule("CoreShares", "new_token", Some(0), &[]),
    rule("CoreShares", "tick", Some(0), &[]),
    rule("CoreShares", "lan_addresses", Some(0), &[]),
    // the MEDIA tile's player (KI-1094): the calls that name a person are held to the account signed in; the others act for it
    rule("CorePlayer", "play", Some(0), &[]),
    rule("CorePlayer", "set_queue", Some(0), &[]),
    // the Browser tile's full web engine (KI-1095): opening a page names the person (held to the account signed in)
    rule("CoreWebEngine", "open", Some(0), &[]),
    rule("CoreShares", "running_total", Some(0), &[]),
    rule("CoreShares", "stop_everything", Some(0), &[]),
    // the person the program says is signed in must be the one signed in on this connection
    rule("CoreSession", "remember", Some(0), &[]),
    rule("CoreSession", "remember_apps_for", Some(0), &[]),
    rule("CoreSession", "remember_items_for", Some(0), &[]),
    // the facets of the core handle the UI program uses (F-SDK-723): the person is always the account signed in on the connection
    rule("CoreAppData", "get", Some(0), &[]),
    rule("CoreAppData", "set", Some(0), &[]),
    rule("CoreAppData", "remove", Some(0), &[]),
    rule("CoreAppData", "keys", Some(0), &[]),
    rule("CoreDesktop", "dock", Some(0), &[]),
    rule("CoreDesktop", "set_dock", Some(0), &[]),
    rule("CoreDesktop", "wallpaper", Some(0), &[]),
    rule("CoreDesktop", "set_wallpaper", Some(0), &[]),
    rule("CoreDesktop", "screen_wallpaper", Some(0), &[]),
    rule("CoreDesktop", "set_screen_wallpaper", Some(0), &[]),
    rule("CoreDesktop", "screen_dock", Some(0), &[]),
    rule("CoreDesktop", "set_screen_dock", Some(0), &[]),
    rule("CoreMedia", "enabled", Some(0), &[]),
    rule("CoreMedia", "set_enabled", Some(0), &[]),
    rule("CoreMedia", "open_sessions", Some(0), &[]),
    rule("CoreMedia", "list_home", Some(0), &[]),
    rule("CoreMedia", "open", Some(0), &[]),
    rule("CoreMedia", "decide", Some(0), &[]),
    rule("CoreMedia", "play", Some(0), &[]),
    rule("CoreMedia", "pause", Some(0), &[]),
    rule("CoreMedia", "seek", Some(0), &[]),
    rule("CoreMedia", "set_rate", Some(0), &[]),
    rule("CoreMedia", "set_volume", Some(0), &[]),
    rule("CoreMedia", "set_mute", Some(0), &[]),
    rule("CoreMedia", "select_track", Some(0), &[]),
    rule("CoreMedia", "poll", Some(0), &[]),
    rule("CoreMedia", "frame", Some(0), &[]),
    rule("CoreMedia", "close", Some(0), &[]),
    rule("CoreBrowser", "enabled", Some(0), &[]),
    rule("CoreBrowser", "set_enabled", Some(0), &[]),
    rule("CoreBrowser", "open_views", Some(0), &[]),
    rule("CoreBrowser", "open", Some(0), &[]),
    rule("CoreBrowser", "close", Some(0), &[]),
    rule("CoreBrowser", "navigate", Some(0), &[]),
    rule("CoreBrowser", "input", Some(0), &[]),
    rule("CoreBrowser", "find", Some(0), &[]),
    rule("CoreBrowser", "state", Some(0), &[]),
    rule("CoreBrowser", "frame", Some(0), &[]),
    rule("CoreBrowser", "prompts", Some(0), &[]),
    rule("CoreBrowser", "waiting_prompts", Some(0), &[]),
    rule("CoreBrowser", "answer_prompt", Some(0), &[]),
    rule("CoreFiles", "list", Some(0), &[]),
    rule("CoreFiles", "read_text", Some(0), &[]),
    rule("CoreFiles", "read_bytes", Some(0), &[]),
    rule("CoreFiles", "change", Some(0), &[]),
    rule("CoreFiles", "decide", Some(0), &[]),
    rule("CoreFiles", "app_list", Some(0), &[]),
    rule("CoreFiles", "app_read_text", Some(0), &[]),
    rule("CoreFiles", "app_files_state", Some(0), &[]),
    rule("CoreFiles", "app_change", Some(0), &[]),
    rule("CoreFiles", "app_home_ask", Some(0), &[]),
    rule("CoreFiles", "cloud_drive", Some(0), &[]),
    rule("CoreFiles", "object_store", Some(0), &[]),
    rule("CoreFiles", "host_door", Some(0), &[]),
    rule("CoreFiles", "app_data_usage", Some(0), &[]),
    rule("CoreFiles", "app_data_view", Some(0), &[]),
    rule("CoreFiles", "net_share_ask", Some(0), &[]),
    rule("CoreFiles", "net_share_answer", Some(0), &[]),
    rule("CoreFiles", "net_share_list", Some(0), &[]),
    rule("CoreFiles", "net_share_stop", Some(0), &[]),
    rule("CoreFiles", "pick_grant", Some(0), &[]),
    rule("CoreFiles", "pick_info", Some(0), &[]),
    rule("CoreFiles", "pick_take_text", Some(0), &[]),
    rule("CoreFiles", "pick_take_bytes", Some(0), &[]),
    rule("CoreFiles", "app_decide", Some(0), &[]),
    rule("CoreHomeFiles", "list_markdown", Some(0), &[]),
    rule("CoreHomeFiles", "read_markdown", Some(0), &[]),
    rule("CorePortFiles", "stat", Some(0), &[]),
    rule("CorePortFiles", "read", Some(0), &[]),
    rule("CorePortFiles", "list_ext", Some(0), &[]),
    rule("CorePortFiles", "list_dirs", Some(0), &[]),
    rule("CorePortFiles", "remove_inside", Some(0), &[]),
    rule("CorePortFiles", "write_copy_beside", Some(0), &[]),
    rule("CorePortFiles", "config_get", Some(0), &[]),
    rule("CorePortFiles", "config_set", Some(0), &[]),
    rule("CoreHostFiles", "availability", Some(0), &[]),
    rule("CoreHostFiles", "consented", Some(0), &[]),
    rule("CoreHostFiles", "consent", Some(0), &[]),
    rule("CoreHostFiles", "home", Some(0), &[]),
    rule("CoreHostFiles", "dest_label", Some(0), &[]),
    rule("CoreHostFiles", "mounts", Some(0), &[]),
    rule("CoreHostFiles", "listing", Some(0), &[]),
    rule("CoreHostFiles", "is_dir", Some(0), &[]),
    rule("CoreHostFiles", "resolve", Some(0), &[]),
    rule("CoreHostFiles", "stats_start", Some(0), &[]),
    rule("CoreHostFiles", "stats_poll", Some(0), &[]),
    rule("CoreHostFiles", "remembered", Some(0), &[]),
    rule("CoreHostFiles", "remember", Some(0), &[]),
    rule("CoreHostFiles", "link", Some(0), &[]),
    rule("CoreHostFiles", "set_write", Some(0), &[]),
    rule("CoreHostFiles", "unlink", Some(0), &[]),
    rule("CoreHostFiles", "plan", Some(0), &[]),
    rule("CoreHostFiles", "copy_start", Some(0), &[]),
    rule("CoreHostFiles", "plan_into", Some(0), &[]),
    rule("CoreHostFiles", "copy_start_into", Some(0), &[]),
    rule("CoreHostFiles", "copy_poll", Some(0), &[]),
    rule("CoreHostFiles", "export", Some(0), &[]),
    rule("CoreHostFiles", "stage_bytes", Some(0), &[]),
    rule("CoreAppActions", "notify", Some(0), &[]),
    rule("CoreAppActions", "start_flow", Some(0), &[]),
    rule("CoreAppActions", "request_tool", Some(0), &[]),
    rule("CoreAppActions", "pending", Some(0), &[]),
    rule("CoreAppActions", "take", Some(0), &[]),
    rule("CorePqSecurity", "status", Some(0), &[]),
    rule("CorePqSecurity", "set", Some(0), &[]),
    rule("CoreOpenAddress", "ask", Some(0), &[]),
    rule("CoreOpenAddress", "answer", Some(0), &[]),
    rule("CoreAppTools", "publish", Some(0), &[]),
    rule("CoreAppTools", "next_call", Some(0), &[]),
    rule("CoreAppTools", "answer", Some(0), &[]),
    rule("CoreAppEvents", "list", Some(0), &[]),
    rule("CoreAppEvents", "apps", Some(0), &[]),
    rule("CoreAppEvents", "register", Some(0), &[]),
    rule("CoreAppEvents", "unregister", Some(0), &[]),
    rule("CoreAppEvents", "set_enabled", Some(0), &[]),
    rule("CoreAppEvents", "start", Some(0), &[]),
    rule("CoreAppEvents", "stop", Some(0), &[]),
    rule("CoreAppEvents", "poll", Some(0), &[]),
    rule("CoreAppEvents", "replay", Some(0), &[]),
    rule("CoreAppEvents", "requeue", Some(0), &[]),
    rule("CoreAppEvents", "permissions_changed", Some(0), &[]),
    rule("CoreAppEvents", "set_permission", Some(0), &[]),
    rule("CoreAppEvents", "permissions", Some(0), &[]),
    rule("CoreAppEvents", "known_apps", Some(0), &[]),
    rule("CoreAppEvents", "publish", Some(0), &[]),
    rule("CoreAppEvents", "wake_at", Some(0), &[]),
    rule("CoreAppEvents", "wake_cancel", Some(0), &[]),
    rule("CoreAppEvents", "wakes", Some(0), &[]),
    rule("CoreTerminal", "open", Some(0), &[]),
    rule("CoreTerminal", "run", Some(0), &[]),
    rule("CoreTerminal", "decide", Some(0), &[]),
    rule("CoreTerminal", "close", Some(0), &[]),
    rule("CoreTerminal", "pty_open", Some(0), &[]),
    rule("CoreTerminal", "pty_open_exec", Some(0), &[]),
    rule("CoreTerminal", "pty_decide", Some(0), &[]),
    rule("CoreTerminal", "pty_key", Some(0), &[]),
    rule("CoreTerminal", "pty_text", Some(0), &[]),
    rule("CoreTerminal", "pty_resize", Some(0), &[]),
    rule("CoreTerminal", "pty_scroll", Some(0), &[]),
    rule("CoreTerminal", "pty_frame", Some(0), &[]),
    rule("CoreTerminal", "pty_close", Some(0), &[]),
    // flows: the environment of a person (the guard of served_flows.rs also re-reads the policy and replaces every `by`)
    rule("ServicesHandle", "flows_jobs", Some(0), &[Claim::Policy(1)]),
    rule("FlowsFacet", "open", Some(0), &[Claim::Policy(1)]),
    rule("FlowsFacet", "answer_permission", Some(0), &[Claim::Policy(1)]),
    rule("FlowsFacet", "start_for_login", Some(0), &[Claim::Policy(1)]),
    // the store's launcher and its update check
    rule("StoreHub", "tiles", Some(1), &[Claim::Policy(0)]),
    rule("StoreHub", "add_dev_tile", Some(1), &[Claim::Policy(0)]),
    rule("StoreUpdates", "update_check_run", Some(1), &[Claim::Policy(0)]),
    // the system components: installing, the channel and the GitHub source are an administrator's (the account is held to the one signed in; the review is checked again in the core)
    rule("StoreComponents", "components_apply", Some(1), &[Claim::NeedAdmin]),
    rule("StoreComponents", "components_set_channel", None, &[Claim::NeedAdmin]),
    rule("StoreComponents", "components_github_set", None, &[Claim::NeedAdmin]),
    // clusters: the role of the person who switches, starts or stops
    rule("ClusterFacet", "switch", Some(2), &[Claim::Role(3)]),
    rule("FleetApi", "start", Some(2), &[Claim::Role(3)]),
    rule("FleetApi", "stop", Some(2), &[Claim::Role(3)]),
    // the dashboard host judges a path by a policy
    rule("DashHost", "read_ok", Some(1), &[Claim::Policy(0)]),
    // the accounts: the actor of a change is rebuilt from its name (AccountsGuarded does the same; both must hold)
    rule("AccountsApi", "create_user", None, &[Claim::Session(0)]),
    rule("AccountsApi", "delete_user", None, &[Claim::Session(0)]),
    rule("AccountsApi", "set_role", None, &[Claim::Session(0)]),
    rule("AccountsApi", "set_overrides", None, &[Claim::Session(0)]),
    rule("AccountsApi", "set_password", None, &[Claim::Session(0)]),
    // skills and packages
    rule("SkillApi", "add", None, &[Claim::ScopeFlags { scope: 0, field: None, shared: 2, own: 3 }]),
    rule("SkillApi", "remove", None, &[Claim::ScopeFlags { scope: 0, field: None, shared: 2, own: 3 }]),
    rule("PackageApi", "install", None, &[Claim::ScopeFlags { scope: 0, field: Some("scope"), shared: 2, own: 3 }]),
    rule("PackageApi", "remove", None, &[Claim::ScopeFlags { scope: 0, field: None, shared: 2, own: 3 }]),
];

/// Authority-carrying arguments of served methods that the core does NOT overwrite, each with the reviewed reason. `Open` ones are known
/// holes with an owner decision pending; `Data` ones are not authority at all (the value is what the person asks for, and the check is made
/// on the account the call names). The audit test fails for a method that is in neither list.
#[cfg(test)]
pub(crate) enum Why {
    /// The argument is the thing asked for, not a right: the target role of a new account, a skill scope, a chat session.
    Data(&'static str),
    /// A known gap recorded in `docs/development/ALPHA-7-DECISIONS.md` (none since alpha.8 SEC3; the variant stays so a new gap is listed
    /// in the open, never silently).
    #[allow(dead_code)]
    Open(&'static str),
}

#[cfg(test)]
pub(crate) const ALLOWED: &[(&str, &str, &str, Why)] = &[
    ("AccountsApi", "create_user", "role", Why::Data("the role the administrator gives the new account; who may give it is the actor, rebuilt from its name")),
    ("AccountsApi", "set_role", "role", Why::Data("the role the administrator sets; the actor is rebuilt from its name")),
    ("AccountsApi", "set_overrides", "ov", Why::Data("the overrides the administrator sets; the actor is rebuilt from its name")),
    ("SessionApi", "save", "s", Why::Data("a chat session (the history), not an account session")),
    ("SessionApi", "remember_turn", "s", Why::Data("a chat session (the history), not an account session")),
    // F-SDK-7493: the program's proxy method keeps the shell's signature, but its arguments are DROPPED: the wire call carries none (served_sharesrestore.rs reads the right from the core's accounts)
    ("B0Services", "shares_restore", "admin", Why::Data("dropped by the program's proxy: the wire call has no argument and the core reads the account's right itself")),
    ("FlowsRuns", "decide", "approved", Why::Data("the person's answer to a pending approval (yes or no); who answers is the account, `by` is replaced in the guard of served_flows.rs")),
];

impl Registry<'_> {
    /// The role of the account `user`, read from the core's accounts.
    pub(crate) fn role_of(&self, user: &str) -> Result<iyakki_sec::policy::Role, String> {
        let accounts = self.side().accounts.ok_or_else(|| Self::missing("accounts"))?;
        accounts.get_public(user).map(|r| r.role).ok_or_else(|| no_account(user))
    }

    /// Whether the account `user` may manage the settings (the shell's "is administrator").
    pub(crate) fn admin_of(&self, user: &str) -> Result<bool, String> {
        self.policy_of(user).map(|p| p.manage_settings)
    }

    /// The names of the accounts that may manage the settings.
    pub(crate) fn admins(&self) -> Result<Vec<String>, String> {
        let accounts = self.side().accounts.ok_or_else(|| Self::missing("accounts"))?;
        Ok(accounts.list_public().into_iter().filter(|r| r.policy().manage_settings).map(|r| r.name).collect())
    }
}

fn no_account(user: &str) -> String {
    format!("{NOT_SERVED}: there is no account {user}")
}

fn slot(a: &mut Value, i: usize) -> Result<&mut Value, String> {
    a.as_array_mut().and_then(|v| v.get_mut(i)).ok_or_else(|| format!("{NOT_SERVED}: the call has no argument {i}"))
}

fn name_at(a: &Value, i: usize) -> Result<String, String> {
    a.get(i).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("{NOT_SERVED}: the call names no account"))
}

fn put<T: serde::Serialize>(a: &mut Value, i: usize, v: &T) -> Result<(), String> {
    *slot(a, i)? = serde_json::to_value(v).map_err(|e| format!("the core's reading cannot be encoded: {e}"))?;
    Ok(())
}

/// The owner a `Scope` value names: `Some(name)` for a personal scope, `None` for the shared one.
fn owner_of(scope: &Value) -> Option<String> {
    scope.get("User").and_then(Value::as_str).map(str::to_string)
}

/// Overwrite every claim of the call with the core's reading. Refuses (and the call does not run) when the account a claim is about is not
/// one of the core's. A call that is not in [`RULES`] is untouched.
pub(crate) fn vouch(reg: &Registry<'_>, iface: &str, method: &str, a: &mut Value) -> Result<(), String> {
    let Some(r) = RULES.iter().find(|r| r.iface == iface && r.method == method) else { return Ok(()) };
    let user = match r.user {
        Some(i) => Some(name_at(a, i)?),
        None => None,
    };
    let need = || user.clone().ok_or_else(|| format!("{NOT_SERVED}: the call names no account"));
    for c in r.claims {
        match c {
            Claim::Policy(i) => put(a, *i, &reg.policy_of(&need()?)?)?,
            Claim::Role(i) => put(a, *i, &reg.role_of(&need()?)?)?,
            Claim::Admin(i) => put(a, *i, &reg.admin_of(&need()?)?)?,
            Claim::Admins(i) => put(a, *i, &reg.admins()?)?,
            Claim::Session(i) => {
                let who = a.get(*i).and_then(|s| s.get("user")).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("{NOT_SERVED}: the session names no account"))?;
                let rec = reg.side().accounts.ok_or_else(|| Registry::missing("accounts"))?.get_public(&who).ok_or_else(|| no_account(&who))?;
                put(a, *i, &iyakki_accounts::Session { user: rec.name.clone(), role: rec.role, policy: rec.policy() })?;
            }
            Claim::NeedAdmin => {
                if let Some(u) = &user {
                    if !reg.admin_of(u)? {
                        return Err(NOT_ADMIN.into());
                    }
                }
            }
            Claim::ScopeFlags { scope, field, shared, own } => {
                let s = a.get(*scope).ok_or_else(|| format!("{NOT_SERVED}: the call has no scope"))?;
                let s = match field {
                    Some(f) => s.get(*f).cloned().unwrap_or(Value::Null),
                    None => s.clone(),
                };
                if let Some(owner) = owner_of(&s) {
                    let p = reg.policy_of(&owner)?;
                    put(a, *own, &p.skills)?;
                    put(a, *shared, &false)?; // a personal scope never needs the shared right
                }
            }
        }
    }
    Ok(())
}

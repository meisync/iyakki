//! The approvals and the record of developer namespaces (F-K8S-32), kept in the developer-mode folder.
//!
//! Three things ask the person at the device's screen, each one time (an approval is used up by the request that waits for it):
//! * `create_ns`: the computer's first use of its namespace (one approval; the card says what the namespace carries),
//! * `reveal`: reading the VALUES of one Secret back to the developer computer (the audit line names the Secret, never a value),
//! * `delete_ns`: unpairing a computer that has a namespace deletes it and everything in it.
//!
//! A request waits [`WAIT_SECS`] for an answer; an approval that nobody uses is dropped after [`USE_SECS`]. Deciding is for
//! administrators only ([`DevMode::kube_decide`]); every step is written to the activity log.

use iyakki_sec::policy::Policy;
use serde::{Deserialize, Serialize};

use super::kubedev::{key_id, namespace_for, KubeRunner};
use super::{DevKey, DevMode};

pub const WAIT_SECS: i64 = 120;
pub const USE_SECS: i64 = 600;
const MAX_PENDING: usize = 8;

/// The gap between two sweeps, and the wait after one that left a deletion undone.
pub const SWEEP_GAP_SECS: i64 = 10;
pub const SWEEP_RETRY_SECS: i64 = 60;

/// The timer's memory: when the next try may be.
#[derive(Default, Debug)]
pub struct SweepTimer {
    pub next: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct KubeApproval {
    pub id: u64,
    /// `create_ns`, `reveal` or `delete_ns`.
    pub kind: String,
    pub computer: String,
    /// The key id of the pairing that asked.
    pub key: String,
    /// The namespace (create, delete) or `<namespace>/<secret>` (reveal).
    pub subject: String,
    /// What the card says.
    pub text: String,
    pub at: i64,
    /// `pending`, `approved` or `denied`.
    pub status: String,
    #[serde(default)]
    pub by: String,
}

/// One namespace made for a pairing.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NsRecord {
    pub computer: String,
    pub ns: String,
    pub key: String,
    pub created: i64,
    /// The computer was unpaired: nobody may use the namespace, it waits for its deletion.
    #[serde(default)]
    pub retiring: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
struct State {
    next: u64,
    approvals: Vec<KubeApproval>,
    namespaces: Vec<NsRecord>,
}

/// Where a request stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KubeAsk {
    /// The person said yes; this answer used the approval up.
    Approved,
    Pending(u64),
    Denied,
}

impl DevMode {
    fn kube_state(&self) -> State {
        let mut st: State = self.read("kubeappr.json");
        let now = self.now();
        // a deletion waits as long as it takes (the person may be away); the others time out
        st.approvals.retain(|a| a.kind == "delete_ns" || match a.status.as_str() {
            "pending" | "denied" => now - a.at < WAIT_SECS,
            _ => now - a.at < USE_SECS,
        });
        st
    }

    fn kube_save(&self, st: &State) -> Result<(), String> {
        self.write("kubeappr.json", st)
    }

    /// Ask for (or use up) the approval of `kind` for `subject`. The first call files the request and answers `Pending`; the card
    /// shows `text`. When the person has approved, the next call answers `Approved` once.
    pub fn kube_ask(&self, k: &DevKey, kind: &str, subject: &str, text: &str) -> Result<KubeAsk, String> {
        if !matches!(kind, "create_ns" | "reveal" | "delete_ns") {
            return Err("kind: create_ns, reveal or delete_ns".into());
        }
        // a trusted dev computer (the switch on the device, level "everything") gets the ONE approval for its own namespace without a
        // card, as it does for shell and patch (the owner's rule for dev machines). Reading a Secret back and deleting a namespace are
        // never covered: they are asked every time.
        if kind == "create_ns" && self.trusted_for(&k.name, "kube").is_some() {
            self.log(&k.name, &k.account, "devmode.kube.approve", &format!("{} {}: {} (trusted dev computer, no card)", k.name, kind, subject), true);
            return Ok(KubeAsk::Approved);
        }
        let _one_at_a_time = super::keys_lock();
        let mut st = self.kube_state();
        let kid = key_id(&k.key);
        let pos = st.approvals.iter().position(|a| a.kind == kind && a.computer == k.name && a.key == kid && a.subject == subject);
        if let Some(i) = pos {
            match st.approvals[i].status.as_str() {
                "approved" => {
                    st.approvals.remove(i);
                    self.kube_save(&st)?;
                    return Ok(KubeAsk::Approved);
                }
                "denied" => {
                    st.approvals.remove(i);
                    self.kube_save(&st)?;
                    return Ok(KubeAsk::Denied);
                }
                _ => return Ok(KubeAsk::Pending(st.approvals[i].id)),
            }
        }
        if st.approvals.iter().filter(|a| a.status == "pending").count() >= MAX_PENDING {
            return Err("too many requests are waiting on the device's screen".into());
        }
        st.next += 1;
        let id = st.next;
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect();
        st.approvals.push(KubeApproval { id, kind: kind.into(), computer: k.name.clone(), key: kid, subject: subject.into(), text: text.clone(), at: self.now(), status: "pending".into(), by: String::new() });
        self.kube_save(&st)?;
        self.log(&k.name, &k.account, "dev.kube.request", &format!("asks: {text}"), true);
        Ok(KubeAsk::Pending(id))
    }

    /// Requests waiting for the person at the screen (and approvals not yet used).
    pub fn kube_pending(&self) -> Vec<KubeApproval> {
        self.kube_state().approvals.into_iter().filter(|a| a.status == "pending").collect()
    }

    /// Say yes or no to a waiting request (administrators, on the device).
    pub fn kube_decide(&self, policy: &Policy, user: &str, id: u64, allow: bool) -> Result<KubeApproval, String> {
        Self::need_admin(policy)?;
        let _one_at_a_time = super::keys_lock();
        let mut st = self.kube_state();
        let a = st.approvals.iter_mut().find(|a| a.id == id && a.status == "pending").ok_or_else(|| format!("no request number {id} is waiting (it may have timed out: ask again from the computer)"))?;
        a.status = if allow { "approved" } else { "denied" }.into();
        a.by = user.into();
        a.at = self.now();
        let a = a.clone();
        self.kube_save(&st)?;
        self.log(user, user, if allow { "devmode.kube.approve" } else { "devmode.kube.deny" }, &format!("{} {}: {}", a.computer, a.kind, a.subject), true);
        Ok(a)
    }

    /// The namespaces made for paired computers (and those waiting for their deletion).
    pub fn kube_namespaces(&self) -> Vec<NsRecord> {
        self.kube_state().namespaces
    }

    /// The record of a computer's namespace, if it has one.
    pub fn kube_namespace_of(&self, computer: &str) -> Option<NsRecord> {
        self.kube_state().namespaces.into_iter().find(|r| r.computer == computer)
    }

    /// Note that the namespace of this pairing was made.
    pub fn kube_note_created(&self, k: &DevKey, ns: &str) -> Result<(), String> {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.kube_state();
        st.namespaces.retain(|r| r.computer != k.name);
        st.namespaces.push(NsRecord { computer: k.name.clone(), ns: ns.into(), key: key_id(&k.key), created: self.now(), retiring: false });
        self.kube_save(&st)?;
        self.log(&k.name, &k.account, "dev.kube.ns.create", &format!("namespace {ns} made after approval"), true);
        Ok(())
    }

    /// A computer was unpaired: if it had a namespace, nobody may use it from now on and its deletion asks on the screen.
    pub(super) fn kube_on_unpair(&self, k: &DevKey) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.kube_state();
        let Some(r) = st.namespaces.iter_mut().find(|r| r.computer == k.name) else { return };
        r.retiring = true;
        let (ns, kid) = (r.ns.clone(), r.key.clone());
        st.next += 1;
        let id = st.next;
        st.approvals.retain(|a| !(a.kind == "delete_ns" && a.subject == ns));
        let text = format!("{} was unpaired: delete its namespace {ns} and everything in it", k.name);
        st.approvals.push(KubeApproval { id, kind: "delete_ns".into(), computer: k.name.clone(), key: kid, subject: ns.clone(), text: text.clone(), at: self.now(), status: "pending".into(), by: String::new() });
        let _ = self.kube_save(&st);
        self.log(&k.name, &k.account, "dev.kube.ns.delete.request", &text, true);
    }

    /// Delete the namespaces whose deletion the person approved. Quiet when there is nothing to do. `audit` gets the system audit
    /// line of each deletion.
    pub fn kube_sweep(&self, runner: &dyn KubeRunner, audit: &dyn Fn(&str, &str)) {
        let todo: Vec<KubeApproval> = self.kube_state().approvals.into_iter().filter(|a| a.kind == "delete_ns" && a.status == "approved").collect();
        for a in todo {
            // only a namespace of the record, named by the core's own rule, is ever deleted
            let known = self.kube_namespaces().iter().any(|r| r.ns == a.subject && r.retiring);
            if !known || namespace_for(a.computer.as_str()).map_or(true, |n| n != a.subject) {
                self.log("system", "", "devmode.kube.ns.delete", &format!("{} is not a retiring developer namespace: not deleted", a.subject), false);
                self.kube_drop_approval(a.id);
                continue;
            }
            match runner.delete_namespace(&a.subject) {
                Ok(()) => {
                    {
                        let _one_at_a_time = super::keys_lock();
                        let mut st = self.kube_state();
                        st.namespaces.retain(|r| r.ns != a.subject);
                        st.approvals.retain(|x| x.id != a.id);
                        let _ = self.kube_save(&st);
                    }
                    self.log(&a.by, &a.by, "devmode.kube.ns.delete", &format!("namespace {} of {} deleted (approved by {})", a.subject, a.computer, a.by), true);
                    audit("devmode.kube.ns.delete", &format!("{} deleted (computer {}, approved by {})", a.subject, a.computer, a.by));
                }
                Err(e) => self.log(&a.by, &a.by, "devmode.kube.ns.delete", &format!("namespace {}: {}", a.subject, e.text()), false),
            }
        }
    }

    /// How many approved deletions wait for the sweep (cheap: reads the record only).
    pub fn kube_sweep_due(&self) -> usize {
        self.kube_state().approvals.iter().filter(|a| a.kind == "delete_ns" && a.status == "approved").count()
    }

    /// One beat of the sweep timer (called every couple of seconds by the developer-mode watcher): when a deletion the person approved
    /// waits and the gap since the last try has passed, run the sweep. Returns true when it ran. A cluster that cannot be reached is
    /// tried again after [`SWEEP_RETRY_SECS`], not on every beat.
    pub fn kube_sweep_tick(&self, timer: &mut SweepTimer, runner: &dyn KubeRunner, audit: &dyn Fn(&str, &str)) -> bool {
        if self.kube_sweep_due() == 0 || self.now() < timer.next || !runner.installed() {
            return false;
        }
        self.kube_sweep(runner, audit);
        timer.next = self.now() + if self.kube_sweep_due() == 0 { SWEEP_GAP_SECS } else { SWEEP_RETRY_SECS };
        true
    }

    fn kube_drop_approval(&self, id: u64) {
        let _one_at_a_time = super::keys_lock();
        let mut st = self.kube_state();
        st.approvals.retain(|x| x.id != id);
        let _ = self.kube_save(&st);
    }
}

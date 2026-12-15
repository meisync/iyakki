//! Tests of the second batch of real Settings ports (data, account, netservices, cluster) over the old fakes: every adapter is built on an `Env` whose old
//! port objects are the old page fakes (`FakeSys`, `FakeAcct`, `FakeNetworkPort`, `FakeDevicePort`), a private data folder per test and the fake core,
//! so the machine is never touched. Jobs on worker threads are waited for with `wait_until`, never slept on. A canary text stands for every secret: it
//! must never come back in an audit line, a sentence or a `Debug` text.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::DevCluster as _;
use iyakki_agent_api::{SshTunnels, UpdateCentre, UpdateFound, UpdatePreview, UpdateTrust, UpdateVersions};
use iyakki_app_settings_netservices::ports::StopWeb;
use iyakki_app_settings_account::ports::{EncHomePort, EncPurpose, EncState, EncStep, ProviderKind, ProviderSpec, Secret as ASecret};
use iyakki_app_settings_cluster::ports::{DevClusterPort, FleetAct, JobDone, Plan, PlanKind, RegistryChoice, Situation};
use iyakki_app_settings_data::ports::{BackupJob, BackupPort, BackupState, InstallPort, InstallState, LineTone, Secret, StoragePort, Trust, UpdJob, UpdState, UpdatesPort, WizStep, WizardPort};
use iyakki_app_settings_netservices::ports::{CertPick, DomainsPort, KeyChoice, LinkState, ListenerChange, RemotePort, RouteDraft, Scheme, SshTunnelsPort, TunnelDraft, VpnPort, VpnSettings, VpnSource};
use iyakki_shared::sshtunnel::Tunnel;
use iyakki_shared::sshtunnel_mgr::{Row, Status as TStatus, TestReport};
use iyakki_testkit::wait_until;

use super::{account, cluster, data, netservices, Env};
use crate::apps::settings::account_port::FakeAcct;
use crate::apps::settings::network_port::FakeNetworkPort;
use crate::apps::settings::system_port::{FakeSys, NoWizards};
use crate::apps::settings_device_port::FakeDevicePort;
use crate::apps::tests::{cx_with_admin_store, MockHost};

const WAIT: Duration = Duration::from_secs(20);
const CANARY: &str = "CANARY-7f3a9c-never-shown";

/// An `Env` over the made-up machine: the old page fakes for the person (`owner`), an administrator or not, one data folder, a host that records a restart.
struct W {
    env: Env,
    sys: Rc<FakeSys>,
    acct: Rc<FakeAcct>,
    host: Arc<MockHost>,
    dir: std::path::PathBuf,
}

fn world(tag: &str, admin: bool) -> W {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    let dir = env.dir.clone();
    let mut sys = FakeSys::new(admin);
    sys.dir = dir.clone();
    let mut acct = FakeAcct::new(admin);
    acct.dir = dir.clone();
    let (sys, acct) = (Rc::new(sys), Rc::new(acct));
    let host = Arc::new(MockHost::default());
    env.admin = admin;
    env.user = "owner".into();
    env.host = host.clone();
    env.policy = if admin { iyakki_sec::policy::Role::Admin.template() } else { iyakki_sec::policy::Role::User.template() };
    env.backup = acct.clone();
    env.account = acct.clone();
    env.vault_p = acct.clone();
    env.providers = acct.clone();
    env.enchome = acct.clone();
    env.storage = sys.clone();
    env.updates = sys.clone();
    W { env, sys, acct, host, dir }
}

fn audited(env: &Env, what: &str) -> bool {
    env.audit_log.recent(500).iter().any(|l| l.contains(what))
}

/// Nothing the adapters touched holds the canary: the shell's audit log, the old fakes' audit lists and the texts handed back.
fn clean(w: &W, texts: &[String]) {
    assert!(!w.env.audit_log.recent(500).iter().any(|l| l.contains(CANARY)), "the audit log holds a secret");
    assert!(!w.acct.audited().iter().any(|l| l.0.contains(CANARY) || l.1.contains(CANARY)), "the account fake's audit list holds a secret");
    assert!(!w.sys.audited().iter().any(|l| l.0.contains(CANARY) || l.1.contains(CANARY)), "the system fake's audit list holds a secret");
    for t in texts {
        assert!(!t.contains(CANARY), "a sentence holds a secret: {t}");
    }
}

// ---- the registry ------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_registry_has_panels_for_eleven_areas_and_the_others_stay_declared_pages() {
    let w = world("sb2-registry", true);
    let r = super::real_registry(&w.env);
    let mut with: Vec<&str> = r.areas().iter().filter(|a| a.panels > 0).map(|a| a.area).collect();
    with.sort_unstable();
    assert_eq!(with, ["account", "agents", "browser", "cluster", "data", "developer", "firewall-shares", "look", "models", "netservices", "network", "people", "screen", "sound-keys", "system", "voice"]);
    for a in r.areas().iter().filter(|a| a.panels == 0) {
        assert!(!a.pages.is_empty(), "{}: its pages are still declared, the classic Settings shows them", a.area);
    }
    for tab in ["backup", "storage", "install", "updates", "wizard", "account", "vault", "vaultstate", "secretproviders", "enchome", "sshtunnels", "vpn", "domains", "remote", "connect", "machines", "sftp", "clientmode", "devcluster", "fleet"] {
        assert!(r.find(tab).is_some(), "{tab} opens a panel");
    }
}

// ---- data: backup ------------------------------------------------------------------------------------------------------------------------

#[test]
fn a_backup_job_runs_on_the_engine_and_is_polled_and_the_passphrase_never_comes_back() {
    let w = world("sb2-backup", true);
    std::fs::create_dir_all(w.dir.join("home")).unwrap();
    std::fs::write(w.dir.join("home").join("hello.txt"), "hello").unwrap();
    let out = w.dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let b = data::RealBackup::new(&w.env);
    assert_eq!(b.all_area_ids().len(), iyakki_shared::backup::AREAS.len());
    assert!(matches!(b.poll(), BackupState::Idle));
    let job = BackupJob::Make { dest: out.display().to_string(), areas: b.all_area_ids(), passphrase: Some(Secret::new(CANARY)) };
    assert!(!format!("{job:?}").contains(CANARY), "the job prints dots for the passphrase");
    b.start(job).unwrap();
    let mut sentences = Vec::new();
    wait_until(WAIT, || match b.poll() {
        BackupState::Finished(r) => {
            sentences.push(format!("{r:?}"));
            true
        }
        _ => false,
    });
    assert!(matches!(b.poll(), BackupState::Idle), "a finished state is handed over once");
    clean(&w, &sentences);
    assert!(!audited(&w.env, "backup"), "the panel writes the audit line, the adapter writes none of its own");
}

#[test]
fn backup_input_is_checked_before_anything_runs_and_the_refusal_does_not_echo_the_passphrase() {
    let w = world("sb2-backup-checks", true);
    let b = data::RealBackup::new(&w.env);
    let short = Secret::new("short");
    let e = b.start(BackupJob::Make { dest: "/tmp".into(), areas: vec!["notes".into()], passphrase: Some(short) }).unwrap_err();
    assert!(e.contains("at least 8 characters") && !e.contains("short"), "{e}");
    assert!(b.start(BackupJob::Make { dest: "/tmp".into(), areas: vec![], passphrase: None }).unwrap_err().contains("Everything is switched off"));
    assert!(b.start(BackupJob::Make { dest: "  ".into(), areas: vec!["notes".into()], passphrase: None }).unwrap_err().contains("Choose the folder"));
    assert!(b.start(BackupJob::Restore { areas: vec!["notes".into()], other_account: false }).unwrap_err().contains("Open a backup file first"));
    assert!(b.start(BackupJob::ChainRestore { chain: vec!["a".into()], areas: vec!["nonsense".into()], passphrase: None }).unwrap_err().contains("is not a backup area"));
    assert!(b.start(BackupJob::System { dest: "/tmp".into(), passphrase: Secret::new("tiny") }).unwrap_err().contains("never written without one"));
    let plain = world("sb2-backup-plain", false);
    let p = data::RealBackup::new(&plain.env);
    assert!(!p.may_manage_settings());
    assert!(p.start(BackupJob::System { dest: "/tmp".into(), passphrase: Secret::new("long enough pass") }).unwrap_err().contains("Only an administrator"));
    assert!(p.start(BackupJob::SystemRestore { file: "/tmp/x.iybak".into(), passphrase: Secret::new("long enough pass") }).unwrap_err().contains("Only an administrator"));
}

#[test]
fn opening_a_missing_backup_file_ends_in_a_sentence_and_the_schedule_round_trips() {
    let w = world("sb2-backup-open", true);
    let b = data::RealBackup::new(&w.env);
    b.start(BackupJob::Open { file: w.dir.join("none.iybak").display().to_string(), passphrase: Some(Secret::new(CANARY)) }).unwrap();
    let mut got = None;
    wait_until(WAIT, || match b.poll() {
        BackupState::Finished(r) => {
            got = Some(r);
            true
        }
        _ => false,
    });
    assert!(got.unwrap().is_err(), "a file that is not there is not opened");
    b.close_file();
    // the schedule
    assert!(!b.schedule().enabled);
    assert!(!b.schedule_off().unwrap(), "there was none");
    let mut s = b.schedule();
    s.dest = w.dir.join("nowhere").display().to_string();
    assert!(b.save_schedule(&s).unwrap_err().contains("folder is not there yet"));
    std::fs::create_dir_all(w.dir.join("sched")).unwrap();
    s.dest = w.dir.join("sched").display().to_string();
    s.hour = 300;
    assert!(b.save_schedule(&s).is_err(), "an hour above 23 is refused");
    s.hour = 3;
    s.every_days = 2;
    let said = b.save_schedule(&s).unwrap();
    assert!(!said.is_empty());
    assert!(b.schedule().enabled && b.schedule().every_days == 2 && b.schedule().hour == 3);
    assert!(b.schedule_text().contains("2"), "{}", b.schedule_text());
    assert!(b.schedule_off().unwrap());
    assert!(!b.schedule().enabled);
}

// ---- data: storage -----------------------------------------------------------------------------------------------------------------------

#[test]
fn storage_reads_the_old_port_keeps_the_signout_choice_and_guards_every_change() {
    let w = world("sb2-storage", true);
    let s = data::RealStorage::new(&w.env);
    let v = s.view();
    assert!(v.disks_allowed && v.devices.is_empty() && !v.virtual_disks, "{v:?}");
    assert!(!v.close_at_signout);
    s.set_close_at_signout(true).unwrap();
    assert!(s.view().close_at_signout, "kept by the old port");
    assert!(s.new_virtual_disk("8G").unwrap_err().contains("no virtual disks"));
    assert!(s.set_usb_compat(true).unwrap_err().contains("not a USB drive"), "no link on the made-up machine");
    assert!(s.use_for_data("sdz").unwrap_err().contains("not a disk of this computer"));
    let plain = world("sb2-storage-plain", false);
    let p = data::RealStorage::new(&plain.env);
    assert_eq!(p.set_usb_compat(true).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.new_virtual_disk("8G").unwrap_err(), "Only administrators change this.");
    assert_eq!(p.restart().unwrap_err(), "Only administrators change this.");
    p.open_disks();
}

#[test]
fn storage_makes_and_removes_a_virtual_disk_the_way_the_old_page_did() {
    use iyakki_core_api::device_types::storage as st;
    let w = world("sb2-storage-virt", true);
    let root = w.dir.join("virt");
    std::fs::create_dir_all(&root).unwrap();
    let v = st::virt::VirtualDisks::open(&root).unwrap();
    let env = crate::apps::settings::StorageEnv { roots: v.roots(), mounter: Arc::new(v.mounter()), virtual_disks: Some(v), mke2fs: "/nonexistent/mke2fs".into(), scratch: root.clone(), data_dir: w.dir.clone() };
    let s = data::RealStorage::with_env(&w.env, env);
    assert!(s.view().virtual_disks && s.view().devices.is_empty());
    assert!(s.new_virtual_disk("nonsense").unwrap_err().contains("such as 8G"));
    let said = s.new_virtual_disk("64M").unwrap();
    assert!(said.contains("Made the virtual disk"), "{said}");
    s.rescan();
    let name = s.view().devices.first().expect("the disk is listed").name.clone();
    assert!(s.remove_virtual_disk(&name).unwrap().contains("Removed"));
    s.rescan();
    assert!(s.view().devices.is_empty());
}

#[test]
fn a_restart_goes_to_the_host_only_for_an_administrator_whose_policy_allows_it() {
    let w = world("sb2-restart", true);
    let s = data::RealStorage::new(&w.env);
    assert!(s.allows_power());
    s.restart().unwrap();
    assert_eq!(w.host.powered_off.lock().unwrap().as_deref(), Some("reboot"));
    let denied = world("sb2-restart-denied", true);
    denied.sys.power_allowed.store(false, std::sync::atomic::Ordering::SeqCst);
    let d = data::RealStorage::new(&denied.env);
    assert_eq!(d.restart().unwrap_err(), "Your account may not restart the machine.");
    assert!(denied.host.powered_off.lock().unwrap().is_none());
}

// ---- data: install -----------------------------------------------------------------------------------------------------------------------

#[test]
fn install_says_why_nothing_can_be_installed_and_starts_nothing_without_an_administrator() {
    let w = world("sb2-install", true);
    let inst = data::RealInstall::with_installer(&w.env, Arc::new(iyakki_core_fake::FakeInstaller::new()));
    assert_eq!(inst.source().unwrap_err(), "nothing to copy from");
    assert!(inst.disks().is_empty());
    assert!(matches!(inst.poll(), InstallState::Idle));
    assert_eq!(inst.table().0, "Auto");
    inst.next_table();
    assert_eq!(inst.table().0, "GPT");
    inst.next_table();
    inst.next_table();
    assert_eq!(inst.table().0, "Auto", "Auto, GPT, MBR, then Auto again");
    assert!(inst.plan("sdz").is_err() && inst.confirm_words("sdz").is_none());
    let c = iyakki_app_settings_data::ports::InstallChoices { zram: "auto".into(), swapfile: "off".into(), hostname: String::new() };
    assert!(inst.start("sdz", &c, "sdz", "10 GB").is_err());
    let plain = world("sb2-install-plain", false);
    let p = data::RealInstall::with_installer(&plain.env, Arc::new(iyakki_core_fake::FakeInstaller::new()));
    assert_eq!(p.start("sdz", &c, "sdz", "10 GB").unwrap_err(), "Only administrators can install.");
    assert_eq!(p.plan("sdz").unwrap_err(), "Only administrators change this.");
}

/// A made-up disk `sdb` of 256 GB with nothing mounted, and a stick to copy from: the fake core's own made-up machine (no raw Os crate and
/// no device path here; `dependency_ratchet.rs`).
fn install_fake_with_disk() -> Arc<iyakki_core_fake::FakeOs> {
    let os = Arc::new(iyakki_core_fake::FakeOs::new());
    os.installer_fake().set_one_disk_and_a_stick("sdb", 256_000_000_000);
    os
}

/// KI-7210 (owner bug, the HP, 2026-12-10): the person pressed Install with the drive name and size typed and the page said
/// `denied (no_card)`: the job ran on its own thread, outside the press, so the core's card found nobody pressing. The press now goes with the job.
#[test]
fn a_persons_press_of_install_reaches_the_core_on_the_job_thread_and_a_remote_or_late_one_is_still_refused() {
    use iyakki_core_api::broker::{Caller, CallerKind};
    use iyakki_core_api::guarded::{GestureCard, GuardedOs};
    use iyakki_core_api::Os as _;
    let w = world("sb2-install-press", true);
    let c = iyakki_app_settings_data::ports::InstallChoices { zram: "auto".into(), swapfile: "off".into(), hostname: String::new() };
    let run = |tag: &str, press: &dyn Fn(&GestureCard, &dyn Fn() -> Result<String, String>) -> Result<String, String>| {
        let fake_os = install_fake_with_disk();
        let fake = fake_os.installer_fake();
        let card = Arc::new(GestureCard::new(Duration::from_secs(1)));
        let d = w.dir.join(tag);
        std::fs::create_dir_all(&d).unwrap();
        let (broker, _log) = iyakki_shared::accessbroker::local(&d, Some(card.clone()));
        let caller = Caller { app: "settings".into(), kind: CallerKind::Builtin, person: "owner".into(), device: "this".into() };
        let guarded = GuardedOs::new(fake_os, broker, caller);
        let inst = data::RealInstall::with_installer(&w.env, guarded.installer());
        let started = press(&card, &|| inst.start("sdb", &c, "sdb", "256.0 GB"));
        let mut done = None;
        wait_until(WAIT, || {
            if let InstallState::Finished(r) = inst.poll() {
                done = Some(r);
            }
            done.is_some()
        });
        (started, done.unwrap(), fake.written().len())
    };
    // the person's own press: the work goes ahead and the installer is asked to write sdb
    let (started, done, written) = run("press", &|card, f| card.dispatch(f));
    assert!(started.is_ok(), "{started:?}");
    assert!(done.is_ok(), "the person pressed Install and the core said: {done:?}");
    assert_eq!(written, 1, "the installer was given the plan");
    // no press at all (a thread nobody pressed for): the core still refuses and nothing is written
    let (_, done, written) = run("nopress", &|_, f| f());
    assert!(done.as_ref().is_err_and(|e| e.contains("no_card")), "{done:?}");
    assert_eq!(written, 0);
    // a key sent from a paired computer is not the person's press
    let (_, done, written) = run("remote", &|card, f| iyakki_core_api::broker::synthetic_input(|| card.dispatch_trusted("laptop", f)));
    assert!(done.as_ref().is_err_and(|e| e.contains("no_card")), "{done:?}");
    assert_eq!(written, 0);
}

// ---- data: system update -----------------------------------------------------------------------------------------------------------------

struct StubCentre {
    data: std::path::PathBuf,
    installed: Mutex<Vec<String>>,
}

impl UpdateCentre for StubCentre {
    fn data(&self) -> std::path::PathBuf {
        self.data.clone()
    }
    fn versions(&self) -> UpdateVersions {
        UpdateVersions { running: "0.1.0".into(), on_disk: "0.1.0".into(), variant: "desktop".into(), previous: None, interrupted: None }
    }
    fn find_packs(&self, root: &std::path::Path) -> Vec<UpdateFound> {
        if root.ends_with("stick") {
            vec![UpdateFound { dir: root.join("pack-1"), version: "0.2.0".into(), variant: "desktop".into(), trust: UpdateTrust::Signed }]
        } else {
            Vec::new()
        }
    }
    fn preview(&self, f: &UpdateFound) -> Result<UpdatePreview, String> {
        Ok(UpdatePreview { from: "0.1.0".into(), to: f.version.clone(), variant: f.variant.clone(), confirm: vec!["no signature".into()], lines: vec!["Changes the boot files.".into()] })
    }
    fn install(&self, f: &UpdateFound, confirmed: bool, user: &str) -> Result<String, String> {
        assert!(confirmed);
        self.installed.lock().unwrap().push(format!("{} by {user}", f.version));
        Ok(format!("Installed {}.", f.version))
    }
    fn rollback(&self, _user: &str) -> Result<String, String> {
        Err("No previous version is kept.".into())
    }
}

#[test]
fn updates_find_preview_and_install_through_the_centre_and_a_non_administrator_changes_nothing() {
    let w = world("sb2-updates", true);
    let stick = w.dir.join("stick");
    std::fs::create_dir_all(&stick).unwrap();
    let centre = Arc::new(StubCentre { data: w.dir.clone(), installed: Mutex::default() });
    let u = data::RealUpdates::new(&w.env).with_centre(centre.clone(), vec![stick.clone()], "boot-1");
    assert_eq!(u.versions().unwrap().running, "0.1.0");
    let packs = u.find("");
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].trust, Trust::Signed);
    let pv = u.preview(&packs[0].id).unwrap();
    assert_eq!(pv.confirm, ["no signature"]);
    assert!(u.preview("gone").unwrap_err().contains("look again"));
    assert!(u.start(UpdJob::Install, None).is_err(), "an install names a pack");
    u.start(UpdJob::Install, Some(&packs[0].id)).unwrap();
    let mut done = None;
    wait_until(WAIT, || match u.poll() {
        UpdState::Finished(r) => {
            done = Some(r);
            true
        }
        _ => false,
    });
    assert_eq!(done.unwrap().unwrap(), "Installed 0.2.0.");
    assert_eq!(centre.installed.lock().unwrap().as_slice(), ["0.2.0 by owner"]);
    assert!(u.start(UpdJob::Rollback, None).unwrap_err().contains("nothing to roll back to"), "no previous version");
    let plain = world("sb2-updates-plain", false);
    let p = data::RealUpdates::new(&plain.env).with_centre(centre.clone(), vec![stick], "boot-1");
    assert_eq!(p.start(UpdJob::Install, Some(&packs[0].id)).unwrap_err(), "Only administrators change this.");
    assert!(p.open_file("/x.tgz").is_err() && p.fetch("https://x/y.tgz").is_err());
    assert_eq!(p.next_check_mode().unwrap_err(), "Only administrators change this.");
    assert_eq!(centre.installed.lock().unwrap().len(), 1, "nothing more was installed");
}

/// A centre that serves nothing: every method is the trait's quiet default (what the UI program gets when the core does not serve the
/// update centre). F-SDK-7498.
struct QuietCentre {
    data: std::path::PathBuf,
}

impl UpdateCentre for QuietCentre {
    fn data(&self) -> std::path::PathBuf {
        self.data.clone()
    }
}

/// F-SDK-7498 (KI-3922): the quiet default of `UpdateCentre::versions` (empty versions, no previous one) is "the core did not serve
/// this", not "no previous version is kept": the port answers None, and a roll back says it cannot read the kept version.
#[test]
fn updates_tell_a_core_that_did_not_serve_the_versions_from_one_that_keeps_no_previous_version() {
    let w = world("sb2-updates-quiet", true);
    let u = data::RealUpdates::new(&w.env).with_centre(Arc::new(QuietCentre { data: w.dir.clone() }), vec![], "boot-1");
    assert!(u.versions().is_none(), "the quiet default is not a version");
    let e = u.start(UpdJob::Rollback, None).unwrap_err();
    assert!(e.contains("cannot read") && !e.contains("nothing to roll back to"), "{e}");
    // a real answer without a previous version still says there is none
    let s = data::RealUpdates::new(&w.env).with_centre(Arc::new(StubCentre { data: w.dir.clone(), installed: Mutex::default() }), vec![], "boot-1");
    assert!(s.versions().is_some_and(|v| v.previous.is_none()));
    assert!(s.start(UpdJob::Rollback, None).unwrap_err().contains("nothing to roll back to"));
}

#[test]
fn the_update_check_settings_move_through_the_old_settings_port_and_the_lines_read_the_store() {
    let w = world("sb2-updates-check", true);
    let u = data::RealUpdates::new(&w.env).with_centre(Arc::new(StubCentre { data: w.dir.clone(), installed: Mutex::default() }), vec![], "boot-1");
    let before = w.sys.settings.lock().unwrap().update_check.mode;
    let said = u.next_check_mode().unwrap();
    assert!(said.starts_with("Checking for updates:"), "{said}");
    assert_ne!(w.sys.settings.lock().unwrap().update_check.mode, before, "the mode moved in the settings the old page writes");
    assert!(audited(&w.env, "settings.update_check"));
    assert!(u.set_source_url("not an address").is_err());
    assert!(u.set_source_url("").unwrap().contains("only apps are checked"));
    assert!(u.next_store().unwrap_err().contains("No store with a checked key"));
    let lines = u.check_lines();
    assert!(lines[0].0.starts_with("Checking for updates:") && lines[0].1 == LineTone::Plain, "{lines:?}");
    assert_eq!(u.compat_lines().len(), 2);
    assert!(u.wizards_waiting().is_empty());
    assert!(u.review_text().is_none());
    assert!(u.start(UpdJob::ComponentsApply, None).unwrap_err().contains("not ready"));
}

// ---- data: setup steps -------------------------------------------------------------------------------------------------------------------

#[test]
fn setup_steps_say_nothing_is_waiting_and_answer_with_a_secret_only_through_the_engine() {
    let w = world("sb2-wizard", true);
    let wz = data::RealWizard::new(&w.env).with_backend(Arc::new(NoWizards));
    assert!(!wz.available());
    assert_eq!(wz.open().unwrap_err(), "No setup is waiting.");
    assert!(wz.step().is_none() && wz.waiting().is_empty());
    assert!(wz.poll().is_none());
    wz.cancel();
    let r = wz.answer(&[("token".into(), iyakki_app_settings_data::ports::WizValue::Secret(Secret::new(CANARY)))]);
    let shown = format!("{r:?}");
    assert!(!shown.contains(CANARY), "the refusal does not echo the answer: {shown}");
    assert!(matches!(wz.step(), None | Some(WizStep::Finished { .. })));
    clean(&w, &[shown]);
}

// ---- account -----------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_password_changes_through_the_account_store_and_neither_password_is_audited_or_printed() {
    let w = world("sb2-account", true);
    let mut env = w.env.clone();
    env.user = "root".into();
    let a = account::ports(&env).0;
    let f = a.facts();
    assert_eq!(f.user, "root");
    let wrong = a.change_password(&ASecret::new("not the password"), &ASecret::new(CANARY)).unwrap_err();
    assert_eq!(wrong, "The current password is wrong.");
    let said = a.change_password(&ASecret::new("rootpass12"), &ASecret::new(CANARY)).unwrap();
    assert!(said.starts_with("Password changed."), "{said}");
    assert!(env.users.lock().unwrap().authenticate("root", CANARY).is_ok(), "the new password signs in");
    assert!(env.users.lock().unwrap().authenticate("root", "rootpass12").is_err(), "the old one does not");
    assert!(!format!("{:?}", ASecret::new(CANARY)).contains(CANARY));
    assert!(!env.audit_log.recent(500).iter().any(|l| l.contains(CANARY) || l.contains("rootpass12")), "no password in the audit log");
}

/// A vault that keeps what it is given in memory, to see that the value arrives whole and nowhere else.
struct RecVault {
    sys: Mutex<Vec<(String, String)>>,
    usr: Mutex<Vec<(String, String)>>,
    locked: bool,
}

impl iyakki_agent_api::VaultRead for RecVault {
    fn system_names(&self) -> Result<Vec<String>, iyakki_shared::vault::VaultError> {
        Ok(self.sys.lock().unwrap().iter().map(|x| x.0.clone()).collect())
    }
    fn system_set(&self, name: &str, value: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        if self.locked {
            return Err(iyakki_shared::vault::VaultError::Locked);
        }
        self.sys.lock().unwrap().push((name.into(), value.into()));
        Ok(())
    }
    fn system_delete(&self, name: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.sys.lock().unwrap().retain(|x| x.0 != name);
        Ok(())
    }
    fn user_names(&self, _user: &str) -> Result<Vec<String>, iyakki_shared::vault::VaultError> {
        Ok(self.usr.lock().unwrap().iter().map(|x| x.0.clone()).collect())
    }
    fn user_set(&self, _user: &str, name: &str, value: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        if self.locked {
            return Err(iyakki_shared::vault::VaultError::Locked);
        }
        self.usr.lock().unwrap().push((name.into(), value.into()));
        Ok(())
    }
    fn user_get(&self, _user: &str, _name: &str) -> Result<zeroize::Zeroizing<String>, iyakki_shared::vault::VaultError> {
        Err(iyakki_shared::vault::VaultError::Locked)
    }
    fn user_delete(&self, _user: &str, name: &str) -> Result<(), iyakki_shared::vault::VaultError> {
        self.usr.lock().unwrap().retain(|x| x.0 != name);
        Ok(())
    }
    fn user_vault_unlocked(&self, _user: &str) -> bool {
        !self.locked
    }
    fn reset_user_vault(&self, _user: &str) -> Result<(), String> {
        self.usr.lock().unwrap().clear();
        Ok(())
    }
    fn answer_secret_request(&self, _u: &str, _i: &str, _n: &str, _v: &str) -> Result<String, String> {
        Err("no".into())
    }
    fn cancel_secret_request(&self, _u: &str, _i: &str) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn a_vault_value_goes_to_the_vault_whole_and_into_no_audit_line_or_sentence() {
    let mut w = world("sb2-vault", true);
    let vault = Arc::new(RecVault { sys: Mutex::default(), usr: Mutex::default(), locked: false });
    w.env.vault = vault.clone();
    let v = account::ports(&w.env).1;
    v.set_secret(false, "mine", &ASecret::new(CANARY)).unwrap();
    v.set_secret(true, "shared", &ASecret::new(CANARY)).unwrap();
    assert_eq!(vault.usr.lock().unwrap().as_slice(), [("mine".to_string(), CANARY.to_string())], "the value arrives whole");
    assert_eq!(v.names(false).unwrap_or_default().len(), 0, "the names come from the old port (the fake account has none)");
    let said = v.delete(false, "mine").unwrap();
    assert!(said.contains("mine") && !said.contains(CANARY));
    // a locked vault says so in words and never shows the value
    let mut l = world("sb2-vault-locked", true);
    l.env.vault = Arc::new(RecVault { sys: Mutex::default(), usr: Mutex::default(), locked: true });
    let lv = account::ports(&l.env).1;
    let e1 = lv.set_secret(true, "x", &ASecret::new(CANARY)).unwrap_err();
    let e2 = lv.set_secret(false, "x", &ASecret::new(CANARY)).unwrap_err();
    assert!(e1.contains("system vault is locked") && e2.contains("personal vault is locked"));
    // only an administrator touches the system vault
    let plain = world("sb2-vault-plain", false);
    let pv = account::ports(&plain.env).1;
    assert_eq!(pv.set_secret(true, "x", &ASecret::new(CANARY)).unwrap_err(), "Only administrators change this.");
    assert_eq!(pv.enable_keyfile("/tmp/k").unwrap_err(), "Only administrators change this.");
    pv.lock_system();
    assert_eq!(plain.acct.locked_calls.load(std::sync::atomic::Ordering::SeqCst), 0, "a person who is not an administrator does not lock the system vault");
    clean(&w, &[e1, e2, said]);
    assert!(pv.default_keyfile().ends_with("vault.key"));
    assert!(pv.user_unlocked());
    assert_eq!(pv.system_state(), (true, true));
}

#[test]
fn unlocking_the_personal_vault_with_a_wrong_password_says_so_without_the_password() {
    let w = world("sb2-vault-unlock", true);
    let v = account::ports(&w.env).1;
    let e = v.unlock_user(&ASecret::new(CANARY)).unwrap_err();
    assert!(!e.contains(CANARY), "{e}");
    clean(&w, &[e]);
}

#[test]
fn secret_providers_keep_the_token_out_of_the_settings_and_every_text() {
    let w = world("sb2-providers", true);
    let p = account::ports(&w.env).3;
    let spec = ProviderSpec { alias: "corp".into(), kind: ProviderKind::Hashicorp, addr: "https://vault.example.org:8200".into(), mount: "secret".into(), namespace: None, token_ref: "vault:corp-token".into() };
    p.check(&spec).unwrap();
    p.store_token("corp-token", &ASecret::new(CANARY)).unwrap();
    assert!(w.acct.audited().iter().any(|l| l.0 == "vault.system.set" && l.1 == "corp-token"), "the old port audits the entry's name");
    p.save(&spec).unwrap();
    assert_eq!(p.providers().len(), 1);
    assert_eq!(p.providers()[0].alias, "corp");
    p.start_test("corp").unwrap();
    let mut r = None;
    wait_until(WAIT, || {
        r = p.poll_test();
        r.is_some()
    });
    assert_eq!(r.unwrap().0, "corp");
    assert!(w.acct.tested.lock().unwrap().contains(&"corp".to_string()));
    let bad = ProviderSpec { alias: "Bad Alias".into(), ..spec.clone() };
    assert!(p.check(&bad).is_err());
    clean(&w, &[]);
    let plain = world("sb2-providers-plain", false);
    let pp = account::ports(&plain.env).3;
    assert_eq!(pp.store_token("x", &ASecret::new(CANARY)).unwrap_err(), "Only administrators change this.");
    assert_eq!(pp.save(&spec).unwrap_err(), "Only administrators change this.");
    assert_eq!(pp.remove("corp").unwrap_err(), "Only administrators change this.");
    assert!(plain.acct.audited().is_empty(), "nothing was written");
}

#[test]
fn the_encrypted_home_asks_for_a_password_in_a_job_and_a_wrong_one_comes_back_as_words() {
    let w = world("sb2-enchome", true);
    let dir = w.dir.clone();
    let e = account::RealEncHome::new(&w.env).with_factory(Arc::new(move || iyakki_enchome::EncHome::for_status(&dir)));
    let st = e.status();
    assert_eq!(st.state, EncState::NotSetUp);
    assert!(!st.describe.is_empty() && !st.plain_copy && !st.has_admin_slot);
    match e.begin(EncPurpose::Create) {
        EncStep::Ask { purpose: EncPurpose::Create, stage: 0, error: None, .. } => {}
        other => panic!("{other:?}"),
    }
    let working = e.submit(&[ASecret::new(CANARY)]);
    assert!(matches!(working, EncStep::Working { is_move: false, .. }), "{working:?}");
    assert!(!format!("{working:?}").contains(CANARY));
    let mut step = None;
    wait_until(WAIT, || {
        step = e.poll();
        step.is_some()
    });
    let shown = format!("{:?}", step.unwrap());
    assert!(!shown.contains(CANARY), "the answer is not echoed: {shown}");
    assert!(shown.contains("Ask") || shown.contains("Done"), "{shown}");
    assert!(e.poll().is_none(), "a finished step is handed over once");
    // the assistant's request comes through as a purpose, once
    iyakki_enchome::form::leave_request(&w.dir, "owner", iyakki_enchome::form::Request::Unlock);
    assert_eq!(e.take_request(), Some(EncPurpose::Unlock));
    assert_eq!(e.take_request(), None);
    e.cancel_move();
    clean(&w, &[shown]);
}

// ---- netservices -------------------------------------------------------------------------------------------------------------------------

/// A tunnel manager over one tunnel in memory.
struct MemTunnels {
    list: Mutex<Vec<Tunnel>>,
    trusted: Mutex<Vec<String>>,
}

impl SshTunnels for MemTunnels {
    fn tunnels(&self) -> Vec<Tunnel> {
        self.list.lock().unwrap().clone()
    }
    fn get(&self, id: &str) -> Option<Tunnel> {
        self.list.lock().unwrap().iter().find(|t| t.id == id).cloned()
    }
    fn rows(&self) -> Vec<Row> {
        self.list.lock().unwrap().iter().map(|t| Row { tunnel: t.clone(), status: TStatus::default() }).collect()
    }
    fn save(&self, mut t: Tunnel, _new_key: bool) -> Result<Tunnel, String> {
        if t.id.is_empty() {
            t.id = "t1".into();
            t.local_port = 18080;
        }
        t.key = if t.key.is_empty() { "made".into() } else { t.key };
        let mut l = self.list.lock().unwrap();
        l.retain(|x| x.id != t.id);
        l.push(t.clone());
        Ok(t)
    }
    fn set_enabled(&self, id: &str, on: bool) -> Result<Tunnel, String> {
        let mut l = self.list.lock().unwrap();
        let t = l.iter_mut().find(|t| t.id == id).ok_or("no such tunnel")?;
        t.enabled = on;
        Ok(t.clone())
    }
    fn remove(&self, id: &str) -> Result<Vec<String>, String> {
        self.list.lock().unwrap().retain(|t| t.id != id);
        Ok(vec![id.into()])
    }
    fn trust(&self, host: &str, port: u16, fingerprint: &str) -> Result<String, String> {
        self.trusted.lock().unwrap().push(format!("{host}:{port} {fingerprint}"));
        Ok("Trusted.".into())
    }
    fn test(&self, _id: &str, _now: u64) -> TestReport {
        TestReport { ok: false, lines: vec!["The host did not answer.".into()], untrusted: Vec::new() }
    }
    fn key_ids(&self) -> Vec<String> {
        vec!["work".into()]
    }
    fn log(&self, id: &str) -> Vec<String> {
        if id == "t1" {
            vec!["10:00:00 Connected.".into()]
        } else {
            Vec::new()
        }
    }
}

fn net_world(tag: &str, admin: bool) -> (Env, Rc<FakeNetworkPort>) {
    let mut w = world(tag, admin);
    let net = Rc::new(FakeNetworkPort::new(tag, admin));
    w.env.net = net.clone();
    w.env.dir = net.dir().to_path_buf();
    (w.env, net)
}

#[test]
fn ssh_tunnels_save_enable_test_and_trust_through_the_manager_and_only_for_an_administrator() {
    let (env, net) = net_world("sb2-tun", true);
    let mgr = Arc::new(MemTunnels { list: Mutex::default(), trusted: Mutex::default() });
    *net.tunnels.lock().unwrap() = mgr.clone();
    let t = netservices::RealTunnels::new(&env);
    assert!(t.tunnels().is_empty() && t.key_ids() == ["work"]);
    let d = TunnelDraft { id: None, name: "Wiki".into(), host: "bastion.example.org".into(), port: 22, user: "me".into(), jump: "me@gate.example.org:2222, gate2.example.org".into(), socks: false, target_host: "wiki.internal".into(), target_port: 80, local_port: 0, key: KeyChoice::New };
    let saved = t.save(&d).unwrap();
    assert!(saved.new_key && saved.address.contains("18080") && !saved.enabled);
    let row = t.tunnels().remove(0);
    assert_eq!(row.state, LinkState::Disabled);
    assert_eq!(row.jump, "me@gate.example.org:2222, me@gate2.example.org:22", "the jump hosts take the tunnel's user when they name none");
    assert!(t.set_enabled(&row.id, true).unwrap().contains("is enabled"));
    assert!(mgr.get(&row.id).unwrap().enabled);
    t.start_test(&row.id).unwrap();
    let mut ans = None;
    wait_until(WAIT, || {
        ans = t.poll_test();
        ans.is_some()
    });
    let ans = ans.unwrap();
    assert!(!ans.ok && ans.untrusted.is_none() && ans.name == "Wiki" && ans.lines[0].contains("did not answer"));
    assert_eq!(t.trust("h", 22, " SHA256:abc ").unwrap(), "Trusted.");
    assert_eq!(mgr.trusted.lock().unwrap().as_slice(), ["h:22 SHA256:abc"]);
    assert!(t.save(&TunnelDraft { id: Some("zzz".into()), ..d.clone() }).unwrap_err().contains("gone"));
    assert!(t.save(&TunnelDraft { jump: "me@g:notaport".into(), ..d.clone() }).unwrap_err().contains("not a port"));
    assert_eq!(t.remove(&row.id).unwrap(), [row.id.clone()]);
    let (penv, pnet) = net_world("sb2-tun-plain", false);
    *pnet.tunnels.lock().unwrap() = mgr;
    let p = netservices::RealTunnels::new(&penv);
    assert_eq!(p.save(&d).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.set_enabled("t1", true).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.trust("h", 22, "x").unwrap_err(), "Only administrators change this.");
    assert_eq!(p.start_test("t1").unwrap_err(), "Only administrators change this.");
    assert!(!audited(&env, "tunnel"), "the panel writes the audit line");
}

/// F-SDK-6301: the tunnel port's `log` is the manager's own log, so the page shows the real lines instead of "the core did not serve it".
#[test]
fn the_tunnel_port_serves_the_log_of_the_manager() {
    let (env, net) = net_world("sb2-tunlog", true);
    let mgr = Arc::new(MemTunnels { list: Mutex::default(), trusted: Mutex::default() });
    *net.tunnels.lock().unwrap() = mgr;
    let t = netservices::RealTunnels::new(&env);
    assert_eq!(t.log("t1"), Some(vec!["10:00:00 Connected.".to_string()]));
    assert_eq!(t.log("other"), Some(Vec::new()), "no lines yet is an answer, not a missing call");
}

#[test]
fn the_vpn_port_serves_a_log_even_with_no_profile() {
    let (env, _net) = net_world("sb2-vpnlog", true);
    let v = netservices::RealVpn::new(&env);
    assert_eq!(v.log("p1"), Some(Vec::new()));
}

#[test]
fn the_vpn_port_hands_the_password_to_the_manager_and_nowhere_else() {
    let (env, _net) = net_world("sb2-vpn", true);
    let v = netservices::RealVpn::new(&env);
    assert!(v.profiles().is_empty() && v.helper_on().is_none());
    assert!(v.set_helper(true).unwrap_err().contains("no privileged VPN helper"));
    let e = v.set_credentials("p1", "me", &iyakki_app_settings_netservices::ports::Secret::new(CANARY)).unwrap_err();
    assert!(!e.contains(CANARY), "{e}");
    // a file is named to the manager (the core opens it, KI-3971): the default manager of the fake core does not serve it, and the program reads nothing itself
    assert!(v.import("x", &VpnSource::File("/nonexistent/profile.conf".into())).unwrap_err().contains("does not serve"));
    assert!(v.import("x", &VpnSource::File(String::new())).unwrap_err().contains("Choose the profile file"));
    let s = VpnSettings { hybrid: false, kill_switch: false, fail_closed: false, filters: "*.corp.example".into() };
    assert!(v.set_settings("p1", &s).unwrap_err().contains("Filters belong to HYBRID"));
    assert!(v.set_enabled("p1", true).is_err(), "no profile, no manager: an answer in words");
    let (penv, _) = net_world("sb2-vpn-plain", false);
    let p = netservices::RealVpn::new(&penv);
    assert_eq!(p.set_credentials("p1", "me", &iyakki_app_settings_netservices::ports::Secret::new(CANARY)).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.remove("p1").unwrap_err(), "Only administrators change this.");
    assert!(!audited(&env, CANARY) && !audited(&penv, CANARY));
}

/// F-SDK-7498 (D-1202-9, lane W4-W2, test first): the domains page asks the manager whether the core serves the facet. The quiet default (`NoS6B`) says no, so its
/// empty route list is "the core did not serve this", not "no routes"; a manager that answers is served, with or without routes.
#[test]
fn domains_tell_a_core_that_did_not_serve_the_facet_from_one_with_no_routes() {
    use iyakki_agent_api::{DomainsMgr, NoS6B};
    struct Answers;
    impl DomainsMgr for Answers {}
    let (env, _net) = net_world("sb2-dom-served", true);
    let quiet = netservices::RealDomains::with_manager(&env, Arc::new(NoS6B));
    assert!(!quiet.served() && quiet.routes().is_empty());
    let served = netservices::RealDomains::with_manager(&env, Arc::new(Answers));
    assert!(served.served() && served.routes().is_empty());
}

#[test]
fn domains_check_a_route_before_it_goes_to_the_manager_and_look_at_the_cluster_on_a_worker() {
    let (env, _net) = net_world("sb2-dom", true);
    let d = netservices::RealDomains::new(&env);
    assert!(d.routes().is_empty() && d.certs().unwrap().is_empty());
    let choices = d.send_choices();
    assert_eq!(choices[0].key, "local");
    assert!(choices.iter().any(|c| c.key == "peer"));
    let draft = RouteDraft { old: None, host: "Store.Local".into(), path: "/".into(), send: "local".into(), local_port: 0, peer_addr: String::new(), peer_port: 0, scheme: Scheme::Http, cert: CertPick::None, websocket: true, public: false };
    assert!(d.save_route(&draft).unwrap_err().contains("Type the port on this device"));
    let https = RouteDraft { local_port: 30580, scheme: Scheme::Https, ..draft.clone() };
    assert!(d.save_route(&https).unwrap_err().contains("needs a certificate"));
    assert!(d.save_route(&RouteDraft { send: "peer".into(), ..draft.clone() }).unwrap_err().contains("VPN address"));
    assert!(d.save_route(&RouteDraft { send: "nope".into(), ..draft.clone() }).unwrap_err().contains("Choose where it goes"));
    assert!(d.import_cert("c", "h", "/nonexistent/chain.pem", "/nonexistent/key.pem").is_err());
    assert!(d.trial_cert("store.local", "/").unwrap_err().contains("Choose a route first"));
    d.discover();
    let mut got = None;
    wait_until(WAIT, || {
        got = d.discovered();
        got.is_some()
    });
    assert!(matches!(got, Some(Ok(0)) | Some(Err(_))), "the made-up manager finds no service");
    assert!(d.discovered().is_none(), "the answer is handed over once");
    let l = d.listener();
    assert!(!l.enabled && !l.running);
    let (penv, _) = net_world("sb2-dom-plain", false);
    let p = netservices::RealDomains::new(&penv);
    assert_eq!(p.save_route(&draft).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.set_listener(&ListenerChange { enabled: Some(true), ..Default::default() }).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.remove_route("a", "/").unwrap_err(), "Only administrators change this.");
}

#[test]
fn remote_access_keeps_web_access_client_links_machines_and_sftp_in_the_old_files_and_managers() {
    let (env, net) = net_world("sb2-remote", true);
    let r = netservices::RealRemote::new(&env);
    // machines for flows: the person's own file, the name of a vault entry and never a token
    assert!(r.machines().is_empty() && r.max_machines() > 0);
    assert!(r.add_machine("lab", "https://lab.example.org:8443", "https://not-a-name", "").unwrap_err().contains("NAME of the vault entry"));
    assert!(r.add_machine("lab", "https://lab.example.org:8443", "lab-token", "").unwrap().contains("Saved the machine lab"));
    assert_eq!(r.machines()[0].token, "lab-token");
    assert!(r.forget_machine("nobody").unwrap_err().contains("No machine has that name"));
    assert!(r.forget_machine("lab").unwrap().contains("Forgot"));
    // web access: the old port's switch
    assert!(!r.web().on && r.web().has_admin_password);
    assert!(r.set_web_port("99999").is_err());
    r.set_web_port("8444").unwrap();
    assert!(r.set_web(true).unwrap().contains("Serving this desktop"));
    assert!(net.web_on.load(std::sync::atomic::Ordering::SeqCst));
    net.admin_password.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(r.set_web(true).unwrap_err().contains("no administrator account with a password"));
    // Stop (D-RA-STOP): a screen closes every listener, no screen asks first and a No changes nothing
    use std::sync::atomic::Ordering::SeqCst;
    net.web_doors.lock().unwrap().push(8443);
    assert_eq!(r.stop_web(false), Ok(StopWeb::Done { say: "No longer serving this desktop to browsers: the port is closed and open sessions end.".into(), detail: "the switch is off; closed 1 boot listener: port 8443".into() }));
    assert!(!net.web_on.load(SeqCst) && net.web_doors.lock().unwrap().is_empty());
    net.web_screen.store(false, SeqCst);
    net.web_on.store(true, SeqCst);
    net.web_doors.lock().unwrap().push(8443);
    assert_eq!(r.stop_web(false), Ok(StopWeb::NeedsCard(iyakki_shared::webaccess::STOP_CARD.to_string())));
    assert!(net.web_on.load(SeqCst) && !net.web_doors.lock().unwrap().is_empty(), "a No changes nothing");
    assert!(matches!(r.stop_web(true), Ok(StopWeb::Done { .. })) && !net.web_on.load(SeqCst));
    net.web_screen.store(true, SeqCst);
    // connect a client: the switch, the link (never in the audit), the device list
    assert!(!r.connect_on() && r.make_link().unwrap_err().contains("Switch client connections on first"));
    r.set_connect(true).unwrap();
    assert!(r.connect_on());
    let link = r.make_link().unwrap();
    assert!(link.url.contains("http") && link.minutes_left >= 1);
    assert!(!audited(&env, &link.url), "the adapter never audits the link");
    assert!(r.devices().is_empty());
    assert!(r.revoke("d9").unwrap_err().contains("no device"));
    // the device's permissions, then the three Mobile view switches (F-MOB-53), all off for a device nobody gave anything
    let perms = r.permissions("d9");
    assert_eq!(perms.len(), iyakki_shared::clientmedia::DEVICE_PERMISSIONS.len() + 4);
    assert_eq!(perms.iter().rev().take(4).rev().map(|p| (p.name.as_str(), p.on)).collect::<Vec<_>>(), [("mobile.view", false), ("mobile.control", false), ("mobile.approve", false), ("mobile.watch", false)]);
    assert!(r.set_permission("d9", iyakki_shared::clientmedia::DEVICE_PERMISSIONS.len(), true).unwrap_err().contains("no device"));
    // sftp: the made-up server serves nothing, the cards still read
    let s = r.sftp();
    assert!(!s.running && s.problem.as_deref() == Some("no account is allowed yet") && s.start_card.contains("SFTP"));
    assert!(r.sftp_add_key("owner", "-----BEGIN OPENSSH PRIVATE KEY-----").unwrap_err().contains("Never paste a private key"));
    assert!(r.sftp_add_key("Bad Name", "ssh-ed25519 AAAA x").unwrap_err().contains("must be a name"));
    assert!(r.sftp_password_login(true).unwrap_err().contains("Allow an account first"));
    // an administrator is needed for every change
    let (penv, _) = net_world("sb2-remote-plain", false);
    let p = netservices::RealRemote::new(&penv);
    assert_eq!(p.set_web(true).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.set_connect(true).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.make_link().unwrap_err(), "Only administrators change this.");
    assert_eq!(p.add_machine("a", "https://a", "t", "").unwrap_err(), "Only administrators change this.");
    assert_eq!(p.sftp_start().unwrap_err(), "Only administrators change this.");
    assert_eq!(p.sftp_next_expiry().unwrap_err(), "Only administrators change this.");
}

#[test]
fn the_signed_offer_is_the_cores_and_only_an_administrator_asks_for_it() {
    let (env, _net) = net_world("sb2-remote-offer", true);
    let r = netservices::RealRemote::new(&env);
    assert!(r.offers_available(), "a computer whose core is asked shows the row to an administrator");
    assert!(r.make_offer().unwrap_err().contains("Switch client connections on first"));
    r.set_connect(true).unwrap();
    // the core of this world has no certificate yet: its sentence comes back, nothing is invented here
    let e = r.make_offer().unwrap_err();
    assert!(e.contains("no certificate"), "{e}");
    let (penv, _) = net_world("sb2-remote-offer-plain", false);
    let p = netservices::RealRemote::new(&penv);
    assert!(!p.offers_available());
    assert_eq!(p.make_offer().unwrap_err(), "Only administrators change this.");
}

/// KI-18401: a UI program newer than its core lists no row the core cannot answer, and a press that comes anyway says it in words.
#[test]
fn an_older_core_has_no_signed_offer_row_and_a_forced_press_says_so_in_plain_words() {
    let (env, net) = net_world("sb2-remote-offer-older", true);
    let r = netservices::RealRemote::new(&env);
    r.set_connect(true).unwrap();
    net.offer_call_missing.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(!r.offers_available(), "the core has no mobile_offer call: the row is not listed");
    let e = r.make_offer().unwrap_err();
    assert!(!e.contains("has no call"), "no raw line: {e}");
    assert_eq!(e, "This computer's core is older and cannot make a signed offer yet; update it.");
}

#[test]
fn a_core_that_serves_the_signed_offer_shows_the_row_and_answers_with_its_own_sentence() {
    let (env, net) = net_world("sb2-remote-offer-newer", true);
    let r = netservices::RealRemote::new(&env);
    r.set_connect(true).unwrap();
    assert!(!net.offer_call_missing.load(std::sync::atomic::Ordering::SeqCst));
    assert!(r.offers_available());
    let e = r.make_offer().unwrap_err();
    assert!(e.contains("no certificate"), "the core's own sentence is kept: {e}");
}

// ---- cluster -----------------------------------------------------------------------------------------------------------------------------

fn cluster_world(tag: &str, admin: bool) -> (Env, Rc<FakeDevicePort>) {
    let w = world(tag, admin);
    let mut env = w.env;
    let fake = Rc::new(FakeDevicePort::new(admin, tag));
    env.cluster = fake.clone();
    env.dir = fake.dir.clone();
    (env, fake)
}

#[test]
fn the_dev_cluster_card_reads_the_supervisor_and_nothing_is_changed_without_a_cluster() {
    let (env, _f) = cluster_world("sb2-dc", true);
    let c = cluster::RealDevCluster::new(&env);
    let m = c.machine();
    assert!(matches!(m.situation, Situation::Free(_)), "{:?}", m.situation);
    assert!(!m.autostart && !m.fixed_ip && !m.offline);
    assert_eq!(c.node_name(), iyakki_shared::k3sdev::NODE_NAME);
    assert!(c.toggle_autostart().unwrap_err().contains("has not installed a cluster"));
    assert!(c.toggle_fixed_ip().unwrap_err().contains("has not installed a cluster"));
    assert!(c.toggle_offline().unwrap_err().contains("has not installed a cluster"));
    assert!(c.logs().unwrap_err().contains("no log of its own"));
    assert!(c.action_plan(&PlanKind::Start).unwrap_err().contains("has not installed a cluster"));
    assert!(c.action_plan(&PlanKind::Setup).is_err());
    assert!(c.reset("wrong").unwrap_err().contains("Type"));
    assert!(c.uninstall("wrong").unwrap_err().contains("Type"));
    // the plans: refused with the reason before anything is looked up (no network on this made-up machine, no cluster to upgrade, no workspace)
    assert_eq!(c.setup_plan(false, "none").unwrap_err(), "No network connection is set up for downloads.");
    assert!(c.setup_plan(true, "none").unwrap_err().contains("podman is not installed"));
    assert!(c.setup_plan(false, "system").unwrap_err().contains("needs podman or docker"));
    assert!(c.upgrade_plan().unwrap_err().contains("has not installed a cluster"));
    assert_eq!(c.registry_plan(0, &RegistryChoice { kind: "in-cluster".into(), host_port: String::new(), https: false, node_port: "30500".into() }).unwrap_err(), "You have no workspace yet (the AI IDE makes them).");
    // a look at the clusters is one worker job; the made-up machine has no tools, so it finds nothing
    c.scan();
    wait_until(WAIT, || !c.scanning() || c.clusters().is_empty());
    assert!(c.clusters().is_empty());
    assert!(c.test("x").unwrap_err().contains("No cluster is selected"));
    assert!(c.set_default_me("x", "").unwrap_err().contains("No cluster is selected"));
    assert!(c.hide("x").unwrap_err().contains("No cluster is selected"));
    assert!(c.disconnect_plan("x", "x").unwrap_err().contains("nothing to disconnect"));
    assert!(c.vault_add("p", "kube", false).unwrap_err().contains("no entry named"), "the vault entry is looked for first");
    c.vault_remove("p").unwrap();
    assert!(c.workspaces().is_empty());
    assert_eq!(c.namespace(0), "default");
    assert!(c.registry(0).is_none());
}

#[test]
fn the_dev_cluster_actions_are_for_administrators_and_run_on_one_worker() {
    let (env, f) = cluster_world("sb2-dc-act", true);
    let c = cluster::RealDevCluster::new(&env);
    let ok = c.reset(iyakki_shared::k3sdev::NODE_NAME).unwrap();
    assert!(ok.contains("Resetting"), "{ok}");
    let mut done = None;
    wait_until(WAIT, || {
        done = c.poll();
        done.is_some()
    });
    assert!(matches!(done, Some(JobDone::Msg(Ok(_)))), "{done:?}");
    assert!(f.cluster.called().iter().any(|x| x == "reset"), "the supervisor was asked: {:?}", f.cluster.called());
    assert!(c.poll().is_none() && c.job().is_none());
    let (penv, _pf) = cluster_world("sb2-dc-plain", false);
    let p = cluster::RealDevCluster::new(&penv);
    assert_eq!(p.reset(iyakki_shared::k3sdev::NODE_NAME).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.logs().unwrap_err(), "Only administrators change this.");
    assert_eq!(p.toggle_autostart().unwrap_err(), "Only administrators change this.");
    assert_eq!(p.action_plan(&PlanKind::Start).unwrap_err(), "Only administrators change this.");
}

fn a_k3s_plan(f: &FakeDevicePort) -> iyakki_shared::k3sdev::Plan {
    let l = f.cluster.layout().clone();
    iyakki_shared::k3sdev::Plan {
        backend: iyakki_shared::k3sdev::Backend::Native,
        version: "v1.31.1+k3s1".into(),
        url: "https://example.invalid/k3s".into(),
        checksum_url: "https://example.invalid/sha256sum".into(),
        expected_sha: "ab".repeat(32),
        file: "k3s".into(),
        size: Some(70_000_000),
        install_path: l.bin(),
        data_dir: l.root.join("data"),
        kubeconfig: l.kubeconfig(),
        log: l.root.join("k3s.log"),
        registry: "in-cluster".into(),
        server: vec!["server".into()],
        pull: Vec::new(),
        create: Vec::new(),
        image: String::new(),
        notes: Vec::new(),
        instance: iyakki_shared::k3sdev::Instance::primary(),
    }
}

fn job_result(c: &cluster::RealDevCluster) -> JobDone {
    let mut done = None;
    wait_until(WAIT, || {
        done = c.poll();
        done.is_some()
    });
    done.expect("the job finished")
}

fn plan_of(c: &cluster::RealDevCluster) -> Plan {
    match job_result(c) {
        JobDone::Plan(p) => p,
        other => panic!("a plan was expected, got {other:?}"),
    }
}

#[test]
fn setting_up_a_local_cluster_looks_the_release_up_shows_the_plan_and_only_the_approval_installs_and_starts() {
    let (env, f) = cluster_world("sb2-dc-setup", true);
    f.net_on.store(true, std::sync::atomic::Ordering::SeqCst);
    *f.lookup.lock().unwrap() = Some(a_k3s_plan(&f));
    let c = cluster::RealDevCluster::new(&env);
    c.setup_plan(false, "in-cluster").unwrap();
    let plan = plan_of(&c);
    assert_eq!(plan.kind, PlanKind::Setup);
    assert!(plan.text.contains("a made-up plan"), "the supervisor's own description: {}", plan.text);
    assert!(plan.blocked.is_empty(), "{}", plan.blocked);
    assert!(f.cluster.called().is_empty(), "looking up changes nothing: {:?}", f.cluster.called());
    assert!(audited(&env, "devcluster.setup.lookup"));
    // the approval installs, then starts, on the one worker
    let said = c.approve(&plan).unwrap();
    assert!(said.contains("Installing"), "{said}");
    match job_result(&c) {
        JobDone::Msg(Ok(t)) => assert!(t.contains("Installed native k3s v1.31.1+k3s1"), "{t}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(f.cluster.called(), vec!["install".to_string(), "start".to_string()]);
    // the same plan cannot be approved twice
    assert!(c.approve(&plan).unwrap_err().contains("ask for the plan again"));
    // a lookup that fails is a sentence, and nothing is kept to approve
    *f.lookup.lock().unwrap() = None;
    c.setup_plan(false, "none").unwrap();
    assert!(matches!(job_result(&c), JobDone::Msg(Err(e)) if e.contains("could not be looked up")));
    assert!(c.approve(&plan).unwrap_err().contains("ask for the plan again"));
}

#[test]
fn a_plan_nobody_asked_for_is_not_approved_and_a_person_who_is_not_an_administrator_gets_no_plan() {
    let (env, f) = cluster_world("sb2-dc-setup-no", true);
    f.net_on.store(true, std::sync::atomic::Ordering::SeqCst);
    let (penv, pf) = cluster_world("sb2-dc-setup-plain", false);
    pf.net_on.store(true, std::sync::atomic::Ordering::SeqCst);
    let p = cluster::RealDevCluster::new(&penv);
    assert_eq!(p.setup_plan(false, "none").unwrap_err(), "Only administrators change this.");
    assert_eq!(p.upgrade_plan().unwrap_err(), "Only administrators change this.");
    assert!(pf.cluster.called().is_empty());
    let c = cluster::RealDevCluster::new(&env);
    let stray = Plan { title: "x".into(), text: "x".into(), blocked: String::new(), kind: PlanKind::Setup };
    assert!(c.approve(&stray).unwrap_err().contains("ask for the plan again"));
    let stray = Plan { title: "x".into(), text: "x".into(), blocked: String::new(), kind: PlanKind::Upgrade };
    assert!(c.approve(&stray).unwrap_err().contains("ask for the plan again"));
    let stray = Plan { title: "x".into(), text: "x".into(), blocked: String::new(), kind: PlanKind::Registry };
    assert!(c.approve(&stray).unwrap_err().contains("ask for the plan again"));
    assert!(f.cluster.called().is_empty());
}

#[test]
fn upgrading_finds_the_newer_release_shows_the_plan_and_the_approval_replaces_the_program() {
    let (env, f) = cluster_world("sb2-dc-up", true);
    f.net_on.store(true, std::sync::atomic::Ordering::SeqCst);
    let c = cluster::RealDevCluster::new(&env);
    assert!(c.upgrade_plan().unwrap_err().contains("has not installed a cluster"));
    *f.cluster.installed.lock().unwrap() = Some(iyakki_shared::k3sdev::State { backend: iyakki_shared::k3sdev::Backend::Native, version: "v1.30.0+k3s1".into(), ..Default::default() });
    // already the latest: a sentence, no plan
    c.upgrade_plan().unwrap();
    assert!(matches!(job_result(&c), JobDone::Msg(Ok(t)) if t.contains("already runs the latest")));
    // a newer one: the plan first
    *f.cluster.upgrade_to.lock().unwrap() = Some(a_k3s_plan(&f));
    c.upgrade_plan().unwrap();
    let plan = plan_of(&c);
    assert_eq!(plan.kind, PlanKind::Upgrade);
    assert!(plan.text.contains("v1.30.0+k3s1") && plan.text.contains("v1.31.1+k3s1") && plan.text.contains("k3s.prev"), "{}", plan.text);
    assert!(f.cluster.called().is_empty());
    c.approve(&plan).unwrap();
    assert!(matches!(job_result(&c), JobDone::Msg(Ok(t)) if t.contains("Upgraded to v1.31.1+k3s1")));
    assert_eq!(f.cluster.called(), vec!["upgrade".to_string()]);
}

#[test]
fn the_registry_of_a_workspace_is_checked_before_a_plan_is_made() {
    let (env, _f) = cluster_world("sb2-dc-reg", true);
    let c = cluster::RealDevCluster::new(&env);
    let choice = |kind: &str, hp: &str| RegistryChoice { kind: kind.into(), host_port: hp.into(), https: false, node_port: "30500".into() };
    assert!(c.registry_plan(0, &choice("in-cluster", "")).unwrap_err().contains("no workspace"));
    let root = env.dir.join("shop-root");
    std::fs::create_dir_all(&root).unwrap();
    iyakki_shared::workspace::Registry::load(&env.dir, &env.user).add("shop", &root).unwrap();
    assert_eq!(c.workspaces(), vec!["shop".to_string()]);
    assert!(c.registry_plan(0, &choice("remote", "")).is_err(), "an existing registry needs host:port");
    assert!(c.registry_plan(0, &choice("nonsense", "")).is_err());
    let e = c.registry_plan(0, &choice("in-cluster", "")).unwrap_err();
    assert!(e.contains("No cluster is chosen for this workspace yet"), "{e}");
    assert!(c.registry_plan(3, &choice("in-cluster", "")).unwrap_err().contains("no workspace"));
}

#[test]
fn the_fleet_view_is_the_managers_and_each_act_goes_through_it_for_an_administrator_only() {
    let (env, net) = net_world("sb2-fleet", true);
    *net.fleet.lock().unwrap() = Ok(iyakki_shared::fleetview::Status {
        me: "me".into(),
        my_fingerprint: "ab:cd".into(),
        listening: Some(7777),
        accept: iyakki_shared::fleetview::Accept::Members,
        fleets: vec![iyakki_shared::fleetview::FleetView {
            id: "f1".into(),
            short: "F1".into(),
            name: "Home".into(),
            version: 1,
            generation: 1,
            i_am_admin: true,
            members: vec![iyakki_shared::fleetview::MemberView { id: "m1".into(), fingerprint: "ab".into(), name: "Lenovo".into(), admin: false, me: false, trusted: true, state: "up".into(), seen_secs_ago: Some(3), address_known: true, transport: "tls".into(), heartbeat: None }],
        }],
        offers: vec![],
        requests: vec![],
        pending: vec![],
        inbox: vec![],
        outbox: vec![],
        tls: true,
        relay: String::new(),
        quiet: String::new(),
        work: Default::default(),
    });
    let f = cluster::ports(&env).1;
    let v = f.view().unwrap();
    assert_eq!((v.accept.as_str(), v.listening, v.tls), ("members", Some(7777), true));
    assert_eq!(v.fleets[0].members[0].name, "Lenovo");
    assert!(!v.accept_label.is_empty());
    assert_eq!(f.act(FleetAct::Tls(false)).unwrap(), "Done.");
    assert_eq!(net.fleet_acts.lock().unwrap().len(), 1);
    let (penv, pnet) = net_world("sb2-fleet-plain", false);
    let p = cluster::ports(&penv).1;
    assert_eq!(p.act(FleetAct::Leave("f1".into())).unwrap_err(), "Only administrators change this.");
    assert!(pnet.fleet_acts.lock().unwrap().is_empty(), "nothing reached the manager");
}

/// KI-5973: the Fleet page's "Share this screen" switch is the core's own call (the one of the chat tool machine_host), so a refusal of the core
/// changes nothing, and only an administrator reaches it.
#[test]
fn the_share_this_screen_switch_is_the_cores_machine_host_call_and_only_for_an_administrator() {
    let mut cx = cx_with_admin_store("sb2-share");
    let os = Arc::new(iyakki_core_fake::FakeOs::new());
    cx.os = os.clone();
    let mut env = cx.settings_env();
    env.admin = true;
    let f = cluster::ports(&env).1;
    os.fleet_fake().refuse(true);
    let e = f.share_screen(true).unwrap_err();
    assert!(e.contains("refused"), "{e}");
    os.fleet_fake().refuse(false);
    env.admin = false;
    let p = cluster::ports(&env).1;
    assert_eq!(p.share_screen(true).unwrap_err(), "Only administrators change this.");
}

// ---- secrets everywhere ------------------------------------------------------------------------------------------------------------------

#[test]
fn a_secret_never_reaches_the_audit_log_or_a_debug_text_through_any_adapter() {
    let w = world("sb2-canary", true);
    let mut texts: Vec<String> = Vec::new();
    // data: a backup passphrase, a typed setup answer
    let (b, _s, _i, _u, wz, _k) = data::ports(&w.env);
    let job = BackupJob::SystemRestore { file: "/nonexistent/x.iybak".into(), passphrase: Secret::new(CANARY) };
    texts.push(format!("{job:?}"));
    texts.push(format!("{:?}", b.start(job)));
    wait_until(WAIT, || match b.poll() {
        BackupState::Finished(r) => {
            texts.push(format!("{r:?}"));
            true
        }
        _ => false,
    });
    texts.push(format!("{:?}", wz.answer(&[("t".into(), iyakki_app_settings_data::ports::WizValue::Secret(Secret::new(CANARY)))])));
    // account: the vault value, the token, a password
    let (a, v, _vs, p, _e, _g, _k) = account::ports(&w.env);
    texts.push(format!("{:?}", v.set_secret(false, "k", &ASecret::new(CANARY))));
    texts.push(format!("{:?}", p.store_token("tok", &ASecret::new(CANARY))));
    texts.push(format!("{:?}", a.change_password(&ASecret::new(CANARY), &ASecret::new(CANARY))));
    texts.push(format!("{:?}", v.unlock_user(&ASecret::new(CANARY))));
    clean(&w, &texts);
    assert!(!format!("{:?}", ASecret::new(CANARY)).contains(CANARY) && !format!("{:?}", Secret::new(CANARY)).contains(CANARY));
}

// ---- F-SDK-9905: Settings, Kept app data over the real roots ---------------------------------------------------------------------------

#[test]
fn the_kept_page_lists_what_a_removal_kept_and_deletes_it_only_on_the_typed_name_by_an_administrator_and_audits_the_app_only() {
    let w = world("sb2-kept", true);
    let home = w.dir.join("home");
    let roots = iyakki_approot::Roots::new(&home);
    roots.ensure("notes").unwrap().write("document/a.txt", b"hello").unwrap();
    roots.remove("notes", &iyakki_approot::RemoveData::Keep).unwrap();
    let kept = data::ports(&w.env).5;
    let list = kept.kept();
    assert_eq!(list.iter().map(|k| k.app.as_str()).collect::<Vec<_>>(), ["notes"]);
    assert_eq!(list[0].total(), 5);
    assert!(kept.delete_kept("notes", "wrong").is_err());
    assert_eq!(kept.kept().len(), 1, "a wrong word deletes nothing");
    assert!(kept.delete_kept("notes", "notes").is_ok());
    assert!(kept.kept().is_empty());
    assert!(audited(&w.env, "appdata.kept.delete"));
    assert!(!w.env.audit_log.recent(500).iter().any(|l| l.contains("a.txt")), "a file name never reaches the audit log");
    // a person who is not an administrator deletes nothing
    let n = world("sb2-kept-user", false);
    let nroots = iyakki_approot::Roots::new(&n.dir.join("home"));
    nroots.ensure("mail").unwrap();
    nroots.remove("mail", &iyakki_approot::RemoveData::Keep).unwrap();
    let nk = data::ports(&n.env).5;
    assert!(nk.delete_kept("mail", "mail").is_err());
    assert_eq!(nk.kept().len(), 1);
}

/// A manager that notes what the page asked it.
struct NoteVpn(Mutex<Vec<String>>);
impl iyakki_agent_api::VpnManager for NoteVpn {
    fn import(&self, name: &str, input: &[u8]) -> Result<iyakki_shared::vpn_mgr::Imported, String> {
        self.0.lock().unwrap().push(format!("import {name} {} bytes", input.len()));
        Err("the fake manager keeps nothing".into())
    }
    fn import_file(&self, name: &str, path: &str) -> Result<iyakki_shared::vpn_mgr::Imported, String> {
        self.0.lock().unwrap().push(format!("import_file {name} {path}"));
        Err("the fake manager keeps nothing".into())
    }
}

#[test]
fn the_vpn_port_names_a_profile_file_to_the_manager_and_never_reads_it_in_the_program() {
    let (env, net) = net_world("sb2-vpnfile", true);
    let m = Arc::new(NoteVpn(Mutex::default()));
    *net.vpn.lock().unwrap() = m.clone();
    let v = netservices::RealVpn::new(&env);
    // a file that exists in the program's own view: the manager still gets only the path
    let f = env.dir.join("office.conf");
    std::fs::write(&f, "[Interface]\nPrivateKey = canary-never-read\n").unwrap();
    let e = v.import("Office", &VpnSource::File(format!(" {} ", f.display()))).unwrap_err();
    assert_eq!(e, "the fake manager keeps nothing");
    assert_eq!(m.0.lock().unwrap().as_slice(), [format!("import_file Office {}", f.display())], "the path is trimmed and nothing else crosses");
    assert!(v.import("Office", &VpnSource::File("   ".into())).unwrap_err().contains("Choose the profile file"), "an empty path never reaches the manager");
    assert_eq!(m.0.lock().unwrap().len(), 1);
}

/// F-SDK-9571 (test first): the Kept page's usage block asks the CORE (the rows of the live apps' folders, biggest first).
#[test]
fn the_kept_page_usage_block_reads_the_cores_rows() {
    let mut w = world("sb2-kept-usage", true);
    let fake = Arc::new(iyakki_core_fake::FakeCore::new());
    fake.file_tree_fake().put_app_usage("owner", "notes", 100, None);
    fake.file_tree_fake().put_app_usage("owner", "mail", 3000, Some(64 << 20));
    w.env.core = fake;
    let kept = data::ports(&w.env).5;
    let rows = kept.usage().unwrap();
    assert_eq!(rows.iter().map(|r| (r.app.as_str(), r.used, r.limit)).collect::<Vec<_>>(), [("mail", 3000, Some(64 << 20)), ("notes", 100, None)]);
}

// ---- F-SET-131 and F-SET-140 (lane set-b, 2026-12-07, test first): a device is online while a session is open; the discovery answer's switch ----

#[test]
fn a_device_is_online_while_a_session_of_it_is_open_and_the_discovery_answer_has_a_switch_for_an_administrator() {
    use iyakki_shared::clientlink as cl;
    let (env, _net) = net_world("sb2-remote-online", true);
    let r = netservices::RealRemote::new(&env);
    r.set_connect(true).unwrap();
    let root = env.dir.clone();
    let dev = cl::enrol_device(&root, "Maria's phone", &"11".repeat(32), "admin", iyakki_clock::now_unix()).unwrap();
    let listed = r.devices();
    assert!(listed.iter().any(|d| d.id == dev.id && !d.online), "a device with no session is offline: {listed:?}");
    let guard = cl::session_online(&dev.id);
    assert!(r.devices().iter().any(|d| d.id == dev.id && d.online), "an open session makes it online");
    drop(guard);
    assert!(r.devices().iter().any(|d| d.id == dev.id && !d.online));
    // the permissions the phone lanes added are in the core's table the page lists
    let names: Vec<String> = r.permissions(&dev.id).into_iter().map(|p| p.name).collect();
    assert!(names.contains(&"clipboard.sync".to_string()) && names.contains(&"files.transfer".to_string()), "{names:?}");
    // the discovery answer: on by default, off by an administrator, said by name
    let d = r.discovery().expect("this core has the answer");
    assert!(d.on && d.product == "IYAKKI" && !d.version.is_empty());
    assert!(r.set_discovery(false).unwrap().contains("no longer answers"));
    assert!(!cl::discovery_on(&root) && !r.discovery().unwrap().on);
    r.set_discovery(true).unwrap();
    assert!(cl::discovery_on(&root));
    let (penv, _) = net_world("sb2-remote-online-plain", false);
    let p = netservices::RealRemote::new(&penv);
    assert_eq!(p.set_discovery(false).unwrap_err(), "Only administrators change this.");
}

// F-MOB-53: the Mobile view switches of a device on the Settings page: the rule of each touch, without a machine.
#[test]
fn the_mobile_view_switch_gives_read_and_answer_and_control_and_approve_need_a_second_touch_each_time() {
    use super::netservices::{mobile_change, mobile_switches};
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<String>>();
    // what the page shows
    let shown = mobile_switches(&s(&["work.read", "work.answer", "work.approve"]));
    assert_eq!(shown.iter().map(|p| (p.name.as_str(), p.on)).collect::<Vec<_>>(), [("mobile.view", true), ("mobile.control", false), ("mobile.approve", true)]);
    assert!(shown[2].what.contains("whoever holds it can allow what an agent asks to do on this computer"));
    // the switch: on gives read and answer and nothing else; off takes everything, also what was given one by one
    let (after, said) = mobile_change(&[], 0, true, false, "Phone").unwrap();
    assert_eq!(after, s(&["work.read", "work.answer"]));
    assert!(said.contains("on for Phone") && said.contains("may not pause or stop work or answer approval cards"), "{said}");
    assert_eq!(mobile_change(&s(&["work.read", "work.answer", "work.control"]), 0, false, false, "Phone").unwrap().0, Vec::<String>::new());
    // control and approve: not while the view is off; the first touch is the question and changes nothing; the second gives exactly that one
    for k in [1, 2] {
        let (no, arm) = mobile_change(&[], k, true, true, "Phone").unwrap_err();
        assert!(no.contains("Switch the Mobile view on first") && !arm, "{no}");
    }
    let held = s(&["work.read", "work.answer"]);
    let (ask, arm) = mobile_change(&held, 2, true, false, "Phone").unwrap_err();
    assert!(arm && ask.contains("Let Phone answer approval cards?") && ask.contains("allow what an agent asks to do on this computer") && ask.contains("Touch the switch again"), "{ask}");
    assert_eq!(mobile_change(&held, 2, true, true, "Phone").unwrap().0, s(&["work.read", "work.answer", "work.approve"]));
    let (ask, arm) = mobile_change(&held, 1, true, false, "Phone").unwrap_err();
    assert!(arm && ask.contains("pause, resume and stop"), "{ask}");
    assert_eq!(mobile_change(&held, 1, true, true, "Phone").unwrap().0, s(&["work.read", "work.answer", "work.control"]));
    // taking one away is never asked and leaves the other as it was
    let all = s(&["work.read", "work.answer", "work.control", "work.approve"]);
    assert_eq!(mobile_change(&all, 2, false, false, "Phone").unwrap().0, s(&["work.read", "work.answer", "work.control"]));
    assert_eq!(mobile_change(&all, 1, false, false, "Phone").unwrap().0, s(&["work.read", "work.answer", "work.approve"]));
    // on again keeps what was given one by one (it is still held); a switch that does not exist is refused
    assert_eq!(mobile_change(&s(&["work.read", "work.approve"]), 0, true, false, "Phone").unwrap().0, s(&["work.read", "work.answer", "work.approve"]));
    assert!(mobile_change(&all, 3, true, true, "Phone").is_err());
}

// F-MOB-124: the Watching switch of a device tile: shown on only while the Mobile view is on and nobody muted it; touching it never gives a scope.
#[test]
fn the_watching_switch_is_on_only_with_the_mobile_view_on_and_no_mute_and_off_is_always_allowed() {
    use super::netservices::{notify_change, notify_switch};
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<String>>();
    let read = s(&["work.read", "work.answer"]);
    assert!(notify_switch(&read, false).on && !notify_switch(&read, true).on && !notify_switch(&[], false).on);
    assert_eq!(notify_switch(&read, false).name, "mobile.watch");
    assert!(notify_switch(&read, false).what.contains("title only") && notify_switch(&read, false).what.contains("veto"));
    assert_eq!(notify_change(&read, false, "Phone").unwrap().0, true, "off mutes");
    assert!(notify_change(&read, false, "Phone").unwrap().1.contains("Watching is off for Phone"));
    assert_eq!(notify_change(&read, true, "Phone").unwrap().0, false, "on un-mutes");
    assert!(notify_change(&[], true, "Phone").unwrap_err().contains("Switch the Mobile view on first"));
    assert_eq!(notify_change(&[], false, "Phone").unwrap().0, true, "off is allowed even when the view is off");
}

// D-CONN-1 (lane mkeep, 2026-12-06, test first): the device tile says until when a device is kept signed in; Sign out ends it, on the core's real files.
#[test]
fn a_device_kept_signed_in_shows_until_when_and_signing_it_out_ends_the_ticket_and_its_session_and_keeps_the_device() {
    use iyakki_shared::clientlink as cl;
    let (env, _net) = net_world("sb2-remote-signout", true);
    let r = netservices::RealRemote::new(&env);
    let root = env.dir.clone();
    let at = iyakki_clock::now_unix();
    let dev = cl::enrol_device(&root, "Maria's phone", &"22".repeat(32), "admin", at).unwrap();
    assert_eq!(r.signed_in_until(&dev.id), None, "nothing kept yet");
    let t = cl::resume::issue(&root, "admin", &dev.id, "stamp", at).unwrap();
    let words = r.signed_in_until(&dev.id).expect("kept");
    assert_eq!(words, cl::resume::date_words(t.until));
    assert!(!words.contains(&t.ticket), "only the date is shown");
    let mark = cl::resume::signout_mark(&root, &dev.id);
    assert!(r.sign_out_device(&dev.id).unwrap().contains("signed out"));
    assert_eq!(r.signed_in_until(&dev.id), None);
    assert_ne!(cl::resume::signout_mark(&root, &dev.id), mark, "an open session of it ends within a second");
    assert!(r.devices().iter().any(|d| d.id == dev.id && d.active), "the device stays added");
    assert!(r.sign_out_device("d-nobody").unwrap_err().contains("no device"));
    cl::resume::issue(&root, "admin", &dev.id, "stamp", at).unwrap();
    assert!(r.sign_out_all().unwrap().contains("Every device"));
    assert_eq!(r.signed_in_until(&dev.id), None);
    let (penv, _) = net_world("sb2-remote-signout-plain", false);
    let p = netservices::RealRemote::new(&penv);
    assert_eq!(p.sign_out_device(&dev.id).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.sign_out_all().unwrap_err(), "Only administrators change this.");
}

// F-CLIENT-14 (lane mkeep, 2026-12-06, test first): the days a kept sign-in lasts, on the core's real client files.
#[test]
fn the_days_a_kept_sign_in_lasts_are_read_and_changed_in_the_core_files_by_an_administrator_only() {
    use iyakki_shared::clientlink as cl;
    let (env, _net) = net_world("sb2-remote-keepdays", true);
    let r = netservices::RealRemote::new(&env);
    assert_eq!(r.keep_days(), Some(14), "the default");
    assert!(r.set_keep_days(7).unwrap().contains("7 days"));
    assert_eq!(cl::resume::days(&env.dir), 7);
    assert!(r.set_keep_days(5).unwrap_err().contains("0, 1, 7, 14 or 30"));
    r.set_keep_days(0).unwrap();
    assert!(cl::resume::issue(&env.dir, "admin", "d1", "s", iyakki_clock::now_unix()).is_err(), "off: no ticket is made");
    let (penv, _) = net_world("sb2-remote-keepdays-plain", false);
    let p = netservices::RealRemote::new(&penv);
    assert_eq!(p.set_keep_days(30).unwrap_err(), "Only administrators change this.");
    assert_eq!(p.keep_days(), Some(14));
}

/// KI-3970 (test first 2026-12-07): the panel builds the sentences "Removed <route>." and "A self-signed trial certificate "<name>" ...", so the port must return the route (host and
/// path) and the certificate NAME, not the whole sentence. The real adapter returned the sentence and the page said it twice (`Removed Removed scn.local/..`).
#[test]
fn the_domains_port_returns_the_route_and_the_certificate_name_for_the_panel_to_wrap() {
    use iyakki_agent_api::DomainsMgr;
    use iyakki_shared::cloudroute::{Access, Route, Scheme as RScheme, Target};
    struct One;
    fn route() -> Route {
        Route { host: "scn.local".into(), path_prefix: "/".into(), target: Target::Local { port: 9500 }, scheme: RScheme::Http, listen: None, websocket: true, redirect_http: false, cert: None, access: Access::Members, client_ca: None }
    }
    impl DomainsMgr for One {
        fn routes(&self) -> Vec<Route> {
            vec![route()]
        }
        fn remove_route(&self, _h: &str, _p: &str) -> Result<Route, String> {
            Ok(route())
        }
        fn make_trial_cert(&self, _h: &str) -> Result<String, String> {
            Ok("scn-local".into())
        }
    }
    let (env, _net) = net_world("sb2-dom-names", true);
    let d = netservices::RealDomains::with_manager(&env, Arc::new(One));
    assert_eq!(d.remove_route("scn.local", "/").unwrap(), "scn.local/", "the route only: the panel says `Removed ...`");
    assert_eq!(d.trial_cert("scn.local", "/").unwrap(), "scn-local", "the certificate name only: the panel says `A self-signed trial certificate ...`");
}

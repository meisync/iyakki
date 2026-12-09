//! The Disks app on the UI SDK (`iyakki-app-disks`) over the shell's real port `CoreDisksPort` and the core's engine on the made-up machine
//! (`iyakki_disksx::disks_fake`): the same chain the older tile's tests run through, nothing here sees a real drive.

use std::sync::Arc;

use iyakki_core_api::diskmodel::DiskEngine;
use iyakki_core_local::diskengine::LocalDiskEngine;
use iyakki_disksx::disks_fake::{blank_stick, machine, Fake};
use iyakki_sec::policy::{Policy, Role};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

use super::disks_sdk::CoreDisksPort;
use super::tests::cx_with_admin_store;
use super::AppCx;
use iyakki_app_disks::DisksApp;

struct Fx {
    h: Host<DisksApp>,
    cx: AppCx,
    f: Arc<Fake>,
    ms: u64,
}

fn fixture(tag: &str, role: Role) -> Fx {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let mut cx = cx_with_admin_store(&format!("{tag}-{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    cx.session.role = role;
    cx.session.policy = Policy::resolve(role, &Default::default());
    let f = machine();
    blank_stick(&f);
    let eng: Arc<dyn DiskEngine> = Arc::new(LocalDiskEngine::over(Arc::new(f.disks())));
    let mut app = DisksApp::new(Box::new(CoreDisksPort::with_engine(&cx, eng, true)));
    app.set_poll_ms(0);
    app.set_cancel_window_ms(0);
    let h = Host::new(app, iyakki_ui_sdk::look::Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[])), Box::new(MemWallpaper::default()));
    let mut x = Fx { h, cx, f, ms: 0 };
    x.settle();
    x
}

impl Fx {
    fn settle(&mut self) {
        for _ in 0..4 {
            self.ms += 10;
            self.h.tick(self.ms);
        }
    }
    fn key(&mut self, k: UiKey) {
        self.h.event(&UiEvent::Key(k));
    }
    fn chr(&mut self, c: char) {
        self.key(UiKey::Char(c));
        self.settle();
    }
    fn text(&mut self, t: &str) {
        self.h.event(&UiEvent::Text(t.into()));
    }
    fn audit(&self) -> String {
        std::fs::read_to_string(self.cx.audit.path_buf()).unwrap_or_default()
    }
    fn pick(&mut self, label_start: &str) {
        let found = self.h.app.shown_drives().iter().position(|l| l.starts_with(label_start)).unwrap_or_else(|| panic!("no drive {label_start}: {:?}", self.h.app.shown_drives()));
        for _ in 0..found {
            self.key(UiKey::Down);
        }
        self.key(UiKey::Enter);
    }
}

#[test]
fn the_sdk_app_lists_every_drive_of_the_core_engine_and_the_system_drive_has_no_eject() {
    let f = fixture("disks-sdk-list", Role::Admin);
    assert_eq!(f.h.app.shown_drives().len(), 6, "{:?}", f.h.app.shown_drives());
    let subs: Vec<String> = f.h.app.drive_subs();
    assert!(subs.iter().any(|s| s.contains("nvme0n1") && s.contains("SYSTEM")), "{subs:?}");
    assert_eq!(subs.iter().filter(|s| s.contains("SYSTEM")).count(), 1);
}

#[test]
fn the_sdk_app_mounts_unmounts_and_ejects_through_the_real_port_and_the_audit_log_says_so() {
    let mut f = fixture("disks-sdk-mount", Role::Admin);
    f.pick("SanDisk");
    assert!(f.h.app.in_drive());
    f.chr('m');
    assert!(f.h.app.status_text().starts_with("Opened at /home/root/media/STICK"), "{}", f.h.app.status_text());
    assert!(f.f.mounts_now().iter().any(|m| m.1 == "/home/root/media/STICK"));
    f.chr('u');
    assert!(f.h.app.status_text().contains("is closed"), "{}", f.h.app.status_text());
    f.chr('e');
    assert_eq!(f.h.app.status_text(), "You can remove it now.");
    assert!(!f.h.app.in_drive(), "an ejected drive leaves the screen");
    let a = f.audit();
    assert!(a.contains("disks.mount") && a.contains("disks.eject") && a.contains("serial=4C530001230815ABCD"), "{a}");
}

#[test]
fn the_three_chat_tools_mount_unmount_and_eject_through_the_real_port_the_system_drive_is_refused_and_the_audit_log_says_so() {
    let mut f = fixture("disks-sdk-tools", Role::Admin);
    // the tools are the ones the screen's buttons call, and each asks
    let specs = iyakki_app_disks::tool_specs();
    assert_eq!(specs.iter().map(|t| (t.name.as_str(), t.ask)).collect::<Vec<_>>(), [("disks_mount", true), ("disks_unmount", true), ("disks_eject", true), ("disks_attach", true)]);
    let r = f.h.app.run_tool("disks_mount", r#"{"partition":"sda1"}"#).unwrap();
    assert!(r.contains("Opening the drive") || r.contains("Opened"), "{r}");
    f.settle();
    assert!(f.f.mounts_now().iter().any(|m| m.1 == "/home/root/media/STICK"), "{:?}", f.f.mounts_now());
    f.h.app.run_tool("disks_unmount", r#"{"partition":"sda1"}"#).unwrap();
    f.settle();
    assert!(!f.f.mounts_now().iter().any(|m| m.1 == "/home/root/media/STICK"));
    // the system drive is refused in the engine's words, whatever the tool says
    let e = f.h.app.run_tool("disks_eject", r#"{"drive":"nvme0n1"}"#).unwrap_err();
    assert!(e.contains("never ejected"), "{e}");
    f.h.app.run_tool("disks_eject", r#"{"drive":"sda"}"#).unwrap();
    f.settle();
    let a = f.audit();
    assert!(a.contains("disks.mount") && a.contains("disks.unmount") && a.contains("disks.eject") && a.contains("serial=4C530001230815ABCD"), "{a}");
}

#[test]
fn a_partition_change_shows_the_engines_plan_needs_the_typed_name_and_writes_only_then() {
    let mut f = fixture("disks-sdk-part", Role::Admin);
    f.pick("Generic");
    f.chr('a');
    assert!(f.h.app.in_manager());
    f.chr('n');
    f.key(UiKey::Enter);
    assert!(f.h.app.review_open());
    assert!(!f.f.wrote(), "the review is a dry run");
    // the wrong name writes nothing and the box stays
    f.text("sdd");
    f.key(UiKey::Enter);
    assert!(f.h.app.review_open() && !f.f.wrote());
    for _ in 0..3 {
        f.key(UiKey::Backspace);
    }
    f.text("9f3a");
    f.key(UiKey::Enter);
    f.settle();
    assert!(f.f.wrote(), "the typed last four of the serial confirm it");
    assert!(f.h.app.status_text().starts_with("Done:"), "{}", f.h.app.status_text());
    let a = f.audit();
    assert!(a.contains("disks.partition.apply") && a.contains("disks.partition.done") && a.contains("drive=sdc size=134217728 serial=SERIAL-SDC-9F3A"), "{a}");
}

#[test]
fn the_sdk_app_takes_a_users_rights_from_the_engine_and_a_user_cannot_open_the_manager() {
    let mut f = fixture("disks-sdk-user", Role::User);
    f.pick("SanDisk");
    f.chr('a');
    assert!(!f.h.app.in_manager());
    assert!(f.h.app.status_text().contains("Only an administrator"), "{}", f.h.app.status_text());
}

// ---- F-SDK-9581: the port hands the shell a request to open Files at a folder inside the person's home (written test first).

#[test]
fn the_port_asks_the_shell_for_files_at_a_folder_inside_the_persons_home_and_refuses_any_other() {
    use iyakki_ui_sdk::disks::DisksPort;
    let f = fixture("disks-sdk-openfiles", Role::User);
    let eng: Arc<dyn DiskEngine> = Arc::new(LocalDiskEngine::over(Arc::new(machine().disks())));
    let mut p = CoreDisksPort::with_engine(&f.cx, eng, true);
    let home = format!("/home/{}", f.cx.session.user);
    assert_eq!(p.take_open_request(), None, "nothing asked yet");
    assert_eq!(p.open_in_files(&format!("{home}/Drives/Backup")), Ok(()));
    assert_eq!(p.take_open_request(), Some(("files".to_string(), "folder:Drives/Backup".to_string())));
    assert_eq!(p.take_open_request(), None, "handed over once");
    for bad in ["/etc", "/mnt/usb", &format!("{home}/../root"), &format!("{home}/Drives/../../x"), "relative/path", &home] {
        let e = p.open_in_files(bad).expect_err(bad);
        assert!(e.contains("Files") || e.contains("folder"), "a sentence for {bad}: {e}");
        assert_eq!(p.take_open_request(), None, "{bad} asks the shell for nothing");
    }
}

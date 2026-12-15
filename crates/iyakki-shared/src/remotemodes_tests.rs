use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
struct Env {
    not_ready: Mutex<BTreeMap<Mode, Readiness>>,
    admins: BTreeSet<String>,
    audit: Mutex<Vec<String>>,
}

impl Env {
    fn new(admins: &[&str]) -> Arc<Env> {
        Arc::new(Env { admins: admins.iter().map(|s| s.to_string()).collect(), ..Env::default() })
    }
    fn down(&self, m: Mode, r: Readiness) {
        self.not_ready.lock().unwrap().insert(m, r);
    }
    fn up(&self, m: Mode) {
        self.not_ready.lock().unwrap().remove(&m);
    }
    fn lines(&self) -> Vec<String> {
        self.audit.lock().unwrap().clone()
    }
}

impl ModeEnv for Env {
    fn readiness(&self, mode: Mode, _who: &str) -> Readiness {
        self.not_ready.lock().unwrap().get(&mode).cloned().unwrap_or_else(Readiness::ready)
    }
    fn is_admin(&self, who: &str) -> bool {
        self.admins.contains(who)
    }
    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.lock().unwrap().push(format!("{who} {action} {detail}"));
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = PathBuf::from("/tmp").join(format!("iyk-modes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn not_built() -> Readiness {
    Readiness::not(Code::NotBuilt, "not built in this image")
}

fn connect_missing() -> Readiness {
    Readiness::not(Code::ConnectMissing, "the IYAKKI connect program is not in use").with_action("Download it here", "/connect/download")
}

#[test]
fn a_fresh_machine_defaults_to_the_screen_picture_and_follows_it() {
    let d = dir("fresh");
    let b = ModeBook::open(&d, Env::new(&["root"]));
    assert_eq!(b.machine_default(), Mode::Pixel);
    assert_eq!(b.wanted("ann"), Mode::Pixel);
    let s = b.status("ann");
    assert_eq!(s.experimental, EXPERIMENTAL);
    assert_eq!((s.machine_default, s.person, s.wanted, s.serving), (Mode::Pixel, None, Mode::Pixel, Some(Mode::Pixel)));
    assert_eq!(s.rows.len(), 3);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_machine_default_is_for_administrators_only_and_is_audited_with_old_and_new() {
    let d = dir("admin");
    let env = Env::new(&["root"]);
    let b = ModeBook::open(&d, env.clone());
    assert_eq!(b.set_default("ann", Mode::Frame).unwrap_err(), ModeError::AdminOnly);
    assert_eq!(b.set_default("", Mode::Frame).unwrap_err(), ModeError::AdminOnly, "nobody signed in is not an administrator");
    assert_eq!(b.machine_default(), Mode::Pixel, "a refused change changes nothing");
    assert!(env.lines().is_empty(), "a refusal writes no change line");
    let s = b.set_default("root", Mode::Browser).unwrap();
    assert_eq!(s.machine_default, Mode::Browser);
    assert_eq!(env.lines(), vec!["root remote.mode.set machine default pixel -> browser".to_string()]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_person_chooses_for_themselves_only_and_the_choice_beats_the_default() {
    let d = dir("person");
    let env = Env::new(&["root"]);
    let b = ModeBook::open(&d, env.clone());
    b.set_default("root", Mode::Frame).unwrap();
    assert_eq!(b.wanted("ann"), Mode::Frame);
    let s = b.set_person("ann", Some(Mode::Pixel)).unwrap();
    assert_eq!((s.person, s.wanted), (Some(Mode::Pixel), Mode::Pixel));
    assert_eq!(b.wanted("bob"), Mode::Frame, "another person is not changed");
    assert_eq!(b.status("bob").person, None);
    b.set_person("ann", None).unwrap();
    assert_eq!(b.wanted("ann"), Mode::Frame, "clearing goes back to the machine default");
    assert!(env.lines().iter().any(|l| l == "ann remote.mode.set own choice machine default -> pixel"), "{:?}", env.lines());
    assert_eq!(b.set_person("../x", Some(Mode::Frame)).unwrap_err(), ModeError::BadName("../x".into()));
    assert_eq!(b.set_person("", Some(Mode::Frame)).unwrap_err(), ModeError::BadName(String::new()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn choices_survive_a_restart_and_a_damaged_file_is_kept_aside_not_trusted() {
    let d = dir("persist");
    let env = Env::new(&["root"]);
    {
        let b = ModeBook::open(&d, env.clone());
        b.set_default("root", Mode::Browser).unwrap();
        b.set_person("ann", Some(Mode::Frame)).unwrap();
    }
    let b = ModeBook::open(&d, env.clone());
    assert_eq!((b.machine_default(), b.person_choice("ann")), (Mode::Browser, Some(Mode::Frame)));
    let mode = std::fs::metadata(d.join(FILE)).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(mode.permissions().mode() & 0o077, 0, "the file is private");
    std::fs::write(d.join(FILE), "{ not json").unwrap();
    let b = ModeBook::open(&d, env);
    assert_eq!(b.machine_default(), Mode::Pixel);
    assert!(d.join(format!("{FILE}.bad")).exists(), "the damaged file is kept");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_combination_of_ready_and_not_ready_serves_the_first_ready_of_the_order() {
    // the order is: the mode asked for, then the screen picture, then the frame
    let d = dir("table");
    for asked in Mode::ALL {
        for bits in 0..8u8 {
            let env = Env::new(&[]);
            let b = ModeBook::open(&d, env.clone());
            let ready = |m: Mode| bits & (1 << Mode::ALL.iter().position(|x| *x == m).unwrap()) != 0;
            for m in Mode::ALL {
                if !ready(m) {
                    env.down(m, not_built());
                }
            }
            let order: Vec<Mode> = [asked, Mode::Pixel, Mode::Frame].into_iter().fold(Vec::new(), |mut v, m| {
                if !v.contains(&m) {
                    v.push(m);
                }
                v
            });
            let expect = order.iter().copied().find(|m| ready(*m));
            let r = b.resolve("tab", Some(asked));
            assert_eq!(r.served, expect, "asked {asked:?} ready bits {bits:03b}");
            assert_eq!(r.fallback.is_some(), expect != Some(asked), "a fallback is reported exactly when the answer is not what was asked");
            if let Some(f) = &r.fallback {
                assert!(!f.banner.text.is_empty(), "never a silent fallback");
                if expect.is_none() {
                    assert_eq!(f.banner.code, Code::NoneReady);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn browser_mode_without_the_connect_program_falls_back_to_the_picture_with_the_banner_and_the_audit_line() {
    let d = dir("banner");
    let env = Env::new(&[]);
    env.down(Mode::Browser, connect_missing());
    let b = ModeBook::open(&d, env.clone());
    let r = b.resolve("ann", Some(Mode::Browser));
    assert_eq!(r.served, Some(Mode::Pixel));
    let f = r.fallback.unwrap();
    assert_eq!(f.banner.code, Code::ConnectMissing);
    assert_eq!(f.banner.code.as_str(), "mode_connect_missing");
    assert_eq!(f.banner.text, "Your own browser mode needs the IYAKKI connect program; showing the screen picture instead.");
    assert_eq!(f.banner.action, Some(Action { label: "Download it here".into(), href: "/connect/download".into() }));
    assert_eq!(env.lines(), vec!["ann remote.mode.fallback requested=browser served=pixel reason=mode_connect_missing".to_string()]);
    assert_eq!(b.status("ann").last_fallback.unwrap().banner.code, Code::ConnectMissing, "the status remembers the last fallback and its reason");
    assert!(b.status("bob").last_fallback.is_none(), "another person does not see it");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_mode_that_fails_after_it_started_is_loud_and_names_the_next_one() {
    let d = dir("failed");
    let env = Env::new(&[]);
    let b = ModeBook::open(&d, env.clone());
    let r = b.failed("fay", Mode::Browser, Code::ConnectFailed, "the pinned certificate did not match");
    assert_eq!(r.served, Some(Mode::Pixel));
    let f = r.fallback.unwrap();
    assert!(f.banner.text.contains("the pinned certificate did not match"), "{}", f.banner.text);
    assert_eq!(f.banner.code.as_str(), "mode_connect_failed");
    assert_eq!(env.lines().len(), 1);
    env.down(Mode::Pixel, Readiness::not(Code::UiProgramDown, "the program that draws the screen is not running"));
    env.down(Mode::Frame, not_built());
    let r = b.failed("fay", Mode::Browser, Code::ConnectFailed, "x");
    assert_eq!(r.served, None);
    let t = r.fallback.unwrap().banner.text;
    assert!(t.contains("the program that draws the screen is not running") && t.contains("not built"), "every machine-side cause is named: {t}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_mode_that_is_not_ready_is_shown_with_its_reason_not_hidden() {
    let d = dir("shown");
    let env = Env::new(&[]);
    env.down(Mode::Frame, not_built());
    let b = ModeBook::open(&d, env.clone());
    let s = b.status("ann");
    let frame = s.rows.iter().find(|r| r.mode == Mode::Frame).unwrap();
    assert!(!frame.ready);
    assert_eq!(frame.code, Some(Code::NotBuilt));
    assert_eq!(frame.reason, "not built in this image");
    let t = s.describe();
    assert!(t.contains("Frame: not ready (mode_not_built): not built in this image"), "{t}");
    assert!(t.contains(EXPERIMENTAL), "{t}");
    env.up(Mode::Frame);
    assert!(b.status("ann").rows.iter().all(|r| r.ready));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_codes_and_names_are_stable_words() {
    let words: Vec<&str> = Code::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(words, ["mode_not_built", "mode_remote_off", "mode_ui_program_down", "mode_too_many_sessions", "mode_connect_missing", "mode_connect_failed", "mode_none_ready"]);
    assert_eq!(Mode::ALL.map(Mode::name), ["frame", "pixel", "browser"]);
    assert_eq!(serde_json::to_string(&Mode::Browser).unwrap(), "\"browser\"");
    assert_eq!(serde_json::to_string(&Code::TooManySessions).unwrap(), "\"mode_too_many_sessions\"");
    for (w, m) in [("Frame", Mode::Frame), ("pixel-stream", Mode::Pixel), ("my-browser", Mode::Browser), ("3", Mode::Browser)] {
        assert_eq!(Mode::parse(w), Some(m), "{w}");
    }
    assert_eq!(Mode::parse("vnc"), None);
}

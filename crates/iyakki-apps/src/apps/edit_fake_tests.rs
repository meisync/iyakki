//! The Edit tile over a fake port (`EditPort`): no services, no session, no host, no cluster, no assistant. The tests in `edit.rs` run the same
//! tile through the real port (`CxPort`) and prove it changed nothing; these prove what the tile asks of its port.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use iyakki_filescope::FileRoots;
use iyakki_shared::chat::Message;

use super::*;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Every answer and every request of the port, in memory.
struct FakePort {
    home: PathBuf,
    read_ok: bool,
    write_ok: bool,
    policy_write: bool,
    full: bool,
    cluster: bool,
    /// Names the policy does not let the person read (the open dialog hides them).
    hidden: Vec<String>,
    /// A run does not answer on its own (the Stop key has something to stop).
    hold: bool,
    run_result: (bool, String),
    destination: Result<String, String>,
    completion: Result<String, String>,
    audit: Mutex<Vec<(String, String)>>,
    jobs: Mutex<Vec<String>>,
    held: Mutex<Vec<(Sender<(bool, String)>, Arc<AtomicBool>)>>,
    stop: Mutex<bool>,
    input: Mutex<Option<String>>,
    asked: Mutex<Vec<String>>,
    shared: Mutex<Vec<String>>,
}

impl FakePort {
    fn new(tag: &str) -> FakePort {
        let home = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-edit-fake-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        FakePort {
            home,
            read_ok: true,
            write_ok: true,
            policy_write: true,
            full: true,
            cluster: true,
            hidden: vec![],
            hold: false,
            run_result: (true, "hello from the run\nsecond line".into()),
            destination: Ok("cloud (big) at api.example.com".into()),
            completion: Ok("println!(\"hi\");".into()),
            audit: Mutex::new(vec![]),
            jobs: Mutex::new(vec![]),
            held: Mutex::new(vec![]),
            stop: Mutex::new(false),
            input: Mutex::new(None),
            asked: Mutex::new(vec![]),
            shared: Mutex::new(vec![]),
        }
    }
    fn audited(&self, action: &str) -> Vec<String> {
        lock(&self.audit).iter().filter(|(a, _)| a == action).map(|(_, s)| s.clone()).collect()
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        let p = self.home.join(name);
        std::fs::write(&p, text).unwrap();
        p
    }
}

impl Drop for FakePort {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl EditPort for FakePort {
    fn file_roots(&self) -> FileRoots {
        FileRoots { home: self.home.clone(), roots: vec![self.home.clone()], mounts: vec![] }
    }
    fn check_read(&self, _real: &Path) -> Result<(), String> {
        if self.read_ok { Ok(()) } else { Err("you may not read here".into()) }
    }
    fn check_write(&self, _real: &Path) -> Result<(), String> {
        if self.write_ok { Ok(()) } else { Err("you may not write here".into()) }
    }
    fn allows_read(&self, path: &str) -> bool {
        !self.hidden.iter().any(|h| path.ends_with(h.as_str()))
    }
    fn allows_write(&self, _path: &str) -> bool {
        self.policy_write
    }
    fn full_terminal(&self) -> bool {
        self.full
    }
    fn audit(&self, action: &str, subject: &str) {
        lock(&self.audit).push((action.into(), subject.into()));
    }

    fn cluster_running(&self) -> bool {
        self.cluster
    }
    fn spawn_run(&self, job: RunJob, cancel: Arc<AtomicBool>, tx: Sender<(bool, String)>) {
        lock(&self.jobs).push(match job {
            RunJob::Wasm { bytes, stdin } => format!("wasm {} bytes, {} bytes of input", bytes.len(), stdin.len()),
            RunJob::Tests { .. } => "tests".into(),
            RunJob::Script { lang, code, stdin } => format!("{lang} {} bytes, {} bytes of input", code.len(), stdin.len()),
        });
        if self.hold {
            lock(&self.held).push((tx, cancel));
        } else {
            let _ = tx.send(self.run_result.clone());
        }
    }
    fn take_run_stop(&self) -> bool {
        std::mem::take(&mut *lock(&self.stop))
    }
    fn take_run_input(&self) -> Option<String> {
        lock(&self.input).take()
    }

    fn assistant_destination(&self) -> Result<String, String> {
        self.destination.clone()
    }
    fn start_completion(&self, history: Vec<Message>) -> Receiver<Result<String, String>> {
        lock(&self.asked).push(history.last().map(|m| m.content.clone()).unwrap_or_default());
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(self.completion.clone());
        rx
    }

    fn ask_share_folder(&self, dir: &str) {
        lock(&self.shared).push(dir.to_string());
    }
}

fn key(a: &mut EditApp, p: &FakePort, k: Key) -> Flow {
    a.handle_with(&Event::Key(k), p)
}
fn typ(a: &mut EditApp, p: &FakePort, s: &str) {
    for c in s.chars() {
        key(a, p, if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
}
fn tick(a: &mut EditApp, p: &FakePort) {
    a.handle_with(&Event::Tick, p);
}
fn opened(p: &FakePort, name: &str, text: &str) -> EditApp {
    let path = p.file(name, text);
    let mut a = EditApp::with_port(p);
    a.open_path_with(p, &path.to_string_lossy()).unwrap();
    a
}
fn says(a: &EditApp, ok: bool, word: &str) -> bool {
    a.status().is_some_and(|(m, k)| *k == ok && m.contains(word))
}

#[test]
fn the_editor_starts_in_the_folder_the_port_names() {
    let p = FakePort::new("start");
    let a = EditApp::with_port(&p);
    assert_eq!(a.dir, p.home);
    assert_eq!(a.confine.as_ref().map(|c| c.home.clone()), Some(p.home.clone()));
    assert!(a.writable && a.path().is_none());
}

#[test]
fn opening_and_saving_ask_the_port_and_write_an_audit_line_each() {
    let p = FakePort::new("save");
    let mut a = opened(&p, "hello.txt", "one\n");
    let real = p.home.join("hello.txt").to_string_lossy().into_owned();
    assert_eq!(p.audited("edit.open"), vec![real.clone()]);
    typ(&mut a, &p, "X");
    key(&mut a, &p, Key::Ctrl('s'));
    assert_eq!(std::fs::read_to_string(p.home.join("hello.txt")).unwrap(), "Xone\n");
    assert_eq!(p.audited("edit.save"), vec![real]);
    assert!(!a.is_dirty());
}

#[test]
fn a_read_the_port_refuses_opens_nothing_and_writes_no_open_line() {
    let mut p = FakePort::new("noread");
    let path = p.file("secret.txt", "no\n");
    p.read_ok = false;
    let mut a = EditApp::with_port(&p);
    let e = a.open_path_with(&p, &path.to_string_lossy()).unwrap_err();
    assert!(e.contains("may not read"), "{e}");
    assert!(a.path().is_none() && p.audited("edit.open").is_empty());
}

#[test]
fn a_write_the_port_refuses_keeps_the_file_and_writes_a_denied_line() {
    let mut p = FakePort::new("nowrite");
    let path = p.file("keep.txt", "keep\n");
    let mut a = EditApp::with_port(&p);
    a.open_path_with(&p, &path.to_string_lossy()).unwrap();
    p.write_ok = false;
    typ(&mut a, &p, "x");
    key(&mut a, &p, Key::Ctrl('s'));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep\n");
    assert_eq!(p.audited("edit.save.denied"), vec![path.to_string_lossy().into_owned()]);
    assert!(says(&a, false, "may not write"), "{:?}", a.status());
    assert!(p.audited("edit.save").is_empty() && a.is_dirty());
}

#[test]
fn a_file_the_policy_does_not_let_the_person_write_opens_read_only() {
    let mut p = FakePort::new("ro");
    p.policy_write = false;
    let a = opened(&p, "ro.txt", "text\n");
    assert!(!a.writable);
}

#[test]
fn f5_runs_webassembly_through_the_port_and_shows_what_came_back() {
    let p = FakePort::new("wasm");
    let mut a = opened(&p, "prog.wasm", "(module)\n");
    a.run_stdin = "hi".into();
    key(&mut a, &p, Key::F(5));
    assert_eq!(lock(&p.jobs).clone(), vec!["wasm 9 bytes, 3 bytes of input".to_string()]);
    assert_eq!(p.audited("edit.run"), vec!["wasm prog.wasm with 3 bytes of input".to_string()]);
    assert!(says(&a, true, "Running prog.wasm"), "{:?}", a.status());
    tick(&mut a, &p);
    assert!(says(&a, true, "prog.wasm finished"), "{:?}", a.status());
    let out = a.output.as_ref().unwrap();
    assert_eq!((out.ok, out.lines.clone()), (true, vec!["hello from the run".to_string(), "second line".to_string()]));
    assert!(a.running.is_none());
}

#[test]
fn a_run_that_fails_says_so() {
    let mut p = FakePort::new("fail");
    p.run_result = (false, "trap: unreachable".into());
    let mut a = opened(&p, "bad.wasm", "(module)\n");
    key(&mut a, &p, Key::F(5));
    tick(&mut a, &p);
    assert!(says(&a, false, "did not finish cleanly"), "{:?}", a.status());
    assert!(!a.output.as_ref().unwrap().ok);
}

#[test]
fn scripts_and_tests_need_the_full_command_line_permission() {
    let mut p = FakePort::new("nofull");
    p.full = false;
    let mut py = opened(&p, "x.py", "print(1)\n");
    key(&mut py, &p, Key::F(5));
    assert!(says(&py, false, "Running scripts needs the full command-line permission"), "{:?}", py.status());
    let mut rs = opened(&p, "x.rs", "fn main() {}\n");
    key(&mut rs, &p, Key::F(5));
    assert!(says(&rs, false, "Running tests needs the full command-line permission"), "{:?}", rs.status());
    assert!(lock(&p.jobs).is_empty() && p.audited("edit.run").is_empty());
    // WebAssembly does not need it
    let mut w = opened(&p, "y.wasm", "(module)\n");
    key(&mut w, &p, Key::F(5));
    assert_eq!(lock(&p.jobs).len(), 1);
}

#[test]
fn a_script_waits_for_the_container_cluster_then_runs_in_it() {
    let mut p = FakePort::new("cluster");
    p.cluster = false;
    let mut a = opened(&p, "job.py", "print(1)\n");
    key(&mut a, &p, Key::F(5));
    assert!(says(&a, false, "container cluster"), "{:?}", a.status());
    assert!(lock(&p.jobs).is_empty() && p.audited("edit.run").is_empty());
    p.cluster = true;
    key(&mut a, &p, Key::F(5));
    assert_eq!(lock(&p.jobs).clone(), vec!["python 9 bytes, 0 bytes of input".to_string()]);
    assert_eq!(p.audited("edit.run"), vec!["python job.py".to_string()]);
    let mut sh = opened(&p, "job.sh", "echo\n");
    key(&mut sh, &p, Key::F(5));
    let mut js = opened(&p, "job.js", "1\n");
    key(&mut js, &p, Key::F(5));
    assert_eq!(p.audited("edit.run")[1..], ["shell job.sh".to_string(), "node job.js".to_string()]);
}

#[test]
fn a_file_of_another_kind_cannot_be_run() {
    let p = FakePort::new("kind");
    let mut a = opened(&p, "notes.txt", "x\n");
    key(&mut a, &p, Key::F(5));
    assert!(says(&a, false, "Only .py, .js, .sh"), "{:?}", a.status());
    assert!(lock(&p.jobs).is_empty());
}

#[test]
fn f8_stops_the_run_tells_it_to_stop_and_writes_a_line() {
    let mut p = FakePort::new("stop");
    p.hold = true;
    let mut a = opened(&p, "long.wasm", "(module)\n");
    key(&mut a, &p, Key::F(5));
    assert!(a.running.is_some());
    key(&mut a, &p, Key::F(8));
    assert!(a.running.is_none());
    assert!(lock(&p.held)[0].1.load(Ordering::SeqCst), "the run was told to stop");
    assert_eq!(p.audited("edit.run.stop"), vec!["long.wasm".to_string()]);
    assert!(says(&a, false, "Stopped long.wasm"), "{:?}", a.status());
    key(&mut a, &p, Key::F(8));
    assert!(says(&a, false, "Nothing is running"), "{:?}", a.status());
}

#[test]
fn the_assistant_can_stop_the_run_and_set_its_input_through_the_port() {
    let mut p = FakePort::new("assist");
    p.hold = true;
    let mut a = opened(&p, "long.wasm", "(module)\n");
    key(&mut a, &p, Key::F(5));
    *lock(&p.input) = Some("a\nb\n".into());
    tick(&mut a, &p);
    assert_eq!(a.run_stdin, "a\\nb");
    assert_eq!(p.audited("edit.run.input"), vec!["4 bytes".to_string()]);
    assert!(a.running.is_some(), "setting the input does not stop the run");
    *lock(&p.stop) = true;
    tick(&mut a, &p);
    assert!(a.running.is_none());
    assert_eq!(p.audited("edit.run.stop"), vec!["long.wasm".to_string()]);
}

#[test]
fn f6_says_where_the_text_would_go_asks_first_and_the_answer_is_a_reviewable_change() {
    let p = FakePort::new("complete");
    let mut a = opened(&p, "m.rs", "fn main() {\n    \n}\n");
    a.buf.set_cursor((1, 4), false);
    key(&mut a, &p, Key::F(6));
    assert!(a.has_modal() && lock(&p.asked).is_empty(), "nothing is sent before the yes");
    assert_eq!(a.dialog_title().unwrap(), "Send 4 lines to cloud (big) at api.example.com to continue at the cursor?");
    key(&mut a, &p, Key::Char('y'));
    assert_eq!(p.audited("edit.complete"), vec!["m.rs".to_string()]);
    assert!(lock(&p.asked)[0].contains("fn main() {\n    <CURSOR>\n}"));
    tick(&mut a, &p);
    assert!(a.in_review(), "{:?}", a.status());
    assert_eq!(a.text(), "fn main() {\n    \n}\n", "the file is unchanged until the change is accepted");
    key(&mut a, &p, Key::Char('a'));
    assert_eq!(a.text(), "fn main() {\n    println!(\"hi\");\n}\n");
}

#[test]
fn f6_without_a_destination_says_why_and_a_failed_answer_is_reported() {
    let mut p = FakePort::new("nodest");
    p.destination = Err("No assistant is set up yet (Settings → AI).".into());
    let mut a = opened(&p, "m.rs", "fn main() {}\n");
    key(&mut a, &p, Key::F(6));
    assert!(!a.has_modal() && says(&a, false, "No assistant"), "{:?}", a.status());
    p.destination = Ok("local".into());
    p.completion = Err("offline".into());
    key(&mut a, &p, Key::F(6));
    key(&mut a, &p, Key::Char('y'));
    tick(&mut a, &p);
    assert!(says(&a, false, "could not continue: offline"), "{:?}", a.status());
    assert!(!a.in_review());
}

#[test]
fn the_context_menu_share_item_asks_the_port_about_the_folder_of_the_file() {
    let p = FakePort::new("share");
    let mut a = opened(&p, "s.txt", "x\n");
    a.context_pick_with("share", &p);
    assert_eq!(lock(&p.shared).clone(), vec![p.home.to_string_lossy().into_owned()]);
    let mut b = EditApp::with_port(&p);
    b.context_pick_with("share", &p);
    assert_eq!(lock(&p.shared).len(), 1, "an unsaved file has no folder to share");
}

#[test]
fn the_open_dialog_lists_only_what_the_policy_lets_the_person_read() {
    let mut p = FakePort::new("dialog");
    p.hidden = vec!["private.txt".into()];
    p.file("public.txt", "p\n");
    p.file("private.txt", "s\n");
    std::fs::create_dir_all(p.home.join("sub")).unwrap();
    let mut a = EditApp::with_port(&p);
    key(&mut a, &p, Key::Ctrl('o'));
    let Some(Modal::Open { picker, .. }) = &a.modal else { panic!("the open dialog") };
    let items: Vec<String> = picker.visible().into_iter().cloned().collect();
    assert_eq!(items, vec!["Type a path…".to_string(), "sub/".to_string(), "public.txt".to_string()]);
}

#[test]
fn the_editor_draws_through_the_fake_port_in_every_state_at_four_sizes() {
    let p = FakePort::new("draw");
    for (w, h) in [(1100u32, 650u32), (640, 480), (360, 640), (1920, 1080)] {
        let mut a = opened(&p, "d.rs", "fn main() {\n    let a = 1;\n}\n");
        let mut g = Gfx::new(w, h);
        for step in 0..6u64 {
            match step {
                1 => {
                    key(&mut a, &p, Key::Ctrl('f'));
                }
                2 => {
                    key(&mut a, &p, Key::Esc);
                    key(&mut a, &p, Key::Ctrl('o'));
                }
                3 => {
                    key(&mut a, &p, Key::Esc);
                    key(&mut a, &p, Key::F(7));
                }
                4 => {
                    key(&mut a, &p, Key::Esc);
                    key(&mut a, &p, Key::F(5));
                }
                5 => {
                    key(&mut a, &p, Key::Esc);
                    let _ = a.propose("<<<<<<< SEARCH\n    let a = 1;\n=======\n    let a = 2;\n>>>>>>> REPLACE\n");
                }
                _ => {}
            }
            a.render_with(&mut g, R::new(0.0, 72.0, w as f32, h as f32 - 72.0), 1.0, &p, step);
        }
    }
}

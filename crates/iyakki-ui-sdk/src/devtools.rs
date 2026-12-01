//! The DEV TOOLS port: what an SDK app needs of the developer tools besides the tools themselves, and nothing else. The thirteen tools are plain
//! functions of the pure leaf crate `iyakki-devtools-engine` (no screen, no file, no socket), re-exported here so the SDK app and the older tile share
//! them; everything that touches the machine goes through a [`DevToolsPort`]: the files the person may read (`@/path` in the input box), the picture
//! writer and the clock for a saved QR code, the clipboard, the audit line, and the two network tools (ping and the port checker), which open sockets
//! and therefore stay on the core's side.
//!
//! The network tools are *started* with one call and *asked for* with another ([`DevToolsPort::net_poll`]) so the same port works behind a tile's single
//! `call` door and in a browser, with no thread in the app.
//!
//! [`MemDevTools`] is the in-memory port for tests and the browser preview. Clones share one state: a test keeps a handle, hands the other to the app and
//! reads every ask (`calls()`), every audit line (`audit()`), the clipboard and the pictures that were saved.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_devtools_engine::{b64, convert, diff, hashes, json, jwt, qrcode, query, regex, tools, url, uuid_time};

/// What a running network check has written so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetState {
    /// The lines so far, in order.
    pub text: String,
    /// The check ended (or was stopped).
    pub finished: bool,
}

/// What the DEV TOOLS app asks of the rest of the system. The port knows who is signed in; the app never names a person or a folder.
pub trait DevToolsPort {
    /// The file `path` as UTF-8 text when the account may read it (at most `max` bytes); the error is a sentence for the person.
    fn read_text_file(&mut self, path: &str, max: u64) -> Result<String, String>;
    /// Write a picture into the person's Pictures folder under the file rules (never over a file: a number is added to the name); the path it went to.
    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> Result<String, String>;
    /// A PNG of straight RGBA pixels with the pixel density `dpi` in its header.
    fn png_with_dpi(&mut self, w: u32, h: u32, rgba: &[u8], dpi: f32) -> Result<Vec<u8>, String>;
    /// `20261105-143012`: the local time for a file name.
    fn stamp(&mut self) -> String;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, detail: &str);
    /// Ping `host` `count` times in the background; a refusal is a sentence.
    fn net_ping(&mut self, host: &str, count: usize) -> Result<(), String>;
    /// Check the ports of `spec` (`22,80,8000-8010`) on `host` in the background.
    fn net_ports(&mut self, host: &str, spec: &str) -> Result<(), String>;
    /// What the running check has written so far; `None` when none runs.
    fn net_poll(&mut self) -> Option<NetState>;
    /// Stop the running check.
    fn net_stop(&mut self);
    /// The text on the clipboard, if any.
    fn clipboard_paste(&mut self) -> Option<String>;
    /// Put a text on the clipboard.
    fn clipboard_copy(&mut self, text: &str);
}

#[derive(Default)]
struct Inner {
    files: Vec<(String, String)>,
    clip: Option<String>,
    audit: Vec<(String, String)>,
    saved: Vec<(String, usize)>,
    calls: Vec<String>,
    net: Option<NetState>,
    /// The lines a started check will have written (taken one more at every poll).
    net_script: Vec<String>,
    net_refusal: Option<String>,
    save_error: Option<String>,
}

/// The in-memory port.
#[derive(Clone, Default)]
pub struct MemDevTools {
    s: Rc<RefCell<Inner>>,
}

impl MemDevTools {
    pub fn new() -> MemDevTools {
        MemDevTools::default()
    }

    /// A port with a readable file and some clipboard text, for the preview.
    pub fn demo() -> MemDevTools {
        let m = MemDevTools::new();
        m.add_file("/home/ada/data.json", "{\"items\":[{\"name\":\"a\",\"age\":31},{\"name\":\"b\",\"age\":20}]}");
        m.set_clipboard(Some("{\"hello\":\"world\",\"n\":[1,2,3]}"));
        m
    }

    pub fn add_file(&self, path: &str, text: &str) {
        self.s.borrow_mut().files.push((path.to_string(), text.to_string()));
    }
    pub fn set_clipboard(&self, t: Option<&str>) {
        self.s.borrow_mut().clip = t.map(str::to_string);
    }
    pub fn clipboard(&self) -> Option<String> {
        self.s.borrow().clip.clone()
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.s.borrow().audit.clone()
    }
    /// The pictures written: (path, bytes).
    pub fn saved(&self) -> Vec<(String, usize)> {
        self.s.borrow().saved.clone()
    }
    /// Every ask the app made, in order (`ping host 5`, `ports host spec`, `stop`, `read path`, ...).
    pub fn calls(&self) -> Vec<String> {
        self.s.borrow().calls.clone()
    }
    /// The lines the next started check writes, one more at every poll; the last poll finishes it.
    pub fn script_net(&self, lines: &[&str]) {
        self.s.borrow_mut().net_script = lines.iter().rev().map(|l| l.to_string()).collect();
    }
    pub fn refuse_net(&self, why: Option<&str>) {
        self.s.borrow_mut().net_refusal = why.map(str::to_string);
    }
    pub fn set_save_error(&self, why: Option<&str>) {
        self.s.borrow_mut().save_error = why.map(str::to_string);
    }

    fn start(&self, call: String) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        s.calls.push(call);
        if let Some(e) = s.net_refusal.clone() {
            return Err(e);
        }
        s.net = Some(NetState { text: String::new(), finished: false });
        Ok(())
    }
}

impl DevToolsPort for MemDevTools {
    fn read_text_file(&mut self, path: &str, max: u64) -> Result<String, String> {
        let mut s = self.s.borrow_mut();
        s.calls.push(format!("read {path}"));
        match s.files.iter().find(|(p, _)| p == path) {
            Some((_, t)) if t.len() as u64 <= max => Ok(t.clone()),
            Some(_) => Err(format!("{path} is too big")),
            None => Err(format!("This account may not read {path}.")),
        }
    }
    fn save_picture(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        let mut s = self.s.borrow_mut();
        s.calls.push(format!("save {name}"));
        if let Some(e) = s.save_error.clone() {
            return Err(e);
        }
        let path = format!("/home/ada/Pictures/{name}");
        s.saved.push((path.clone(), bytes.len()));
        Ok(path)
    }
    fn png_with_dpi(&mut self, w: u32, h: u32, _rgba: &[u8], _dpi: f32) -> Result<Vec<u8>, String> {
        Ok(vec![0x89; (w * h) as usize % 7 + 8])
    }
    fn stamp(&mut self) -> String {
        "20261105-143012".into()
    }
    fn audit(&mut self, action: &str, detail: &str) {
        self.s.borrow_mut().audit.push((action.to_string(), detail.to_string()));
    }
    fn net_ping(&mut self, host: &str, count: usize) -> Result<(), String> {
        self.start(format!("ping {host} {count}"))
    }
    fn net_ports(&mut self, host: &str, spec: &str) -> Result<(), String> {
        self.start(format!("ports {host} {spec}"))
    }
    fn net_poll(&mut self) -> Option<NetState> {
        let mut s = self.s.borrow_mut();
        let mut st = s.net.clone()?;
        if st.finished {
            return Some(st);
        }
        if let Some(l) = s.net_script.pop() {
            if !st.text.is_empty() {
                st.text.push('\n');
            }
            st.text.push_str(&l);
        }
        st.finished = s.net_script.is_empty() && !st.text.is_empty();
        s.net = Some(st.clone());
        Some(st)
    }
    fn net_stop(&mut self) {
        let mut s = self.s.borrow_mut();
        s.calls.push("stop".into());
        if let Some(n) = s.net.as_mut() {
            n.finished = true;
        }
    }
    fn clipboard_paste(&mut self) -> Option<String> {
        self.s.borrow().clip.clone()
    }
    fn clipboard_copy(&mut self, text: &str) {
        self.s.borrow_mut().clip = Some(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_memory_port_reads_files_under_the_rules_and_keeps_what_it_is_given() {
        let mut m = MemDevTools::demo();
        assert!(m.read_text_file("/home/ada/data.json", 1000).unwrap().contains("items"));
        assert!(m.read_text_file("/etc/shadow", 1000).unwrap_err().contains("may not read"));
        assert!(m.read_text_file("/home/ada/data.json", 3).unwrap_err().contains("too big"));
        m.clipboard_copy("x");
        assert_eq!(m.clipboard().as_deref(), Some("x"));
        assert_eq!(m.save_picture("a.png", &[1, 2, 3]).unwrap(), "/home/ada/Pictures/a.png");
        assert_eq!(m.saved(), vec![("/home/ada/Pictures/a.png".to_string(), 3)]);
    }

    #[test]
    fn a_scripted_check_writes_one_line_per_poll_and_ends_with_the_last() {
        let mut m = MemDevTools::new();
        m.script_net(&["one", "two"]);
        assert!(m.net_poll().is_none(), "nothing runs yet");
        m.net_ping("host", 5).unwrap();
        assert_eq!(m.net_poll().unwrap(), NetState { text: "one".into(), finished: false });
        assert_eq!(m.net_poll().unwrap(), NetState { text: "one\ntwo".into(), finished: true });
        m.refuse_net(Some("no"));
        assert_eq!(m.net_ports("h", "22").unwrap_err(), "no");
    }
}

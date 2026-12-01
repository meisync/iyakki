//! Settings -> Host access as a `SettingsPanel` (deep link `tab:hostaccess`): the folders of the host computer shared with this account (window mode), what each one
//! allows, its size and whether it can be reached, and the actions on one: share a folder read-only, switch it to read-write, make it a copy, unlink it (each of
//! the last two asked first), import files, and the audit trail of everything done with host files. Where host files do not exist the page says so and why.
//! The folder dialogs of the old page (a file browser) are a path typed into a form here; the port checks the path (inside the home folder, not hidden).
//!
//! Keys: Up and Down choose; `a` add a folder, `i` import, `m` change mode, `c` convert to a copy, `u` unlink, `l` the audit trail. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{HostAccessPort, Mount};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "host files folders share import export drag drop computer home read-only link copy unplugged audit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Add,
    Import,
    Mode,
    Convert,
    ConvertYes,
    Unlink,
    UnlinkYes,
    Trail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormKind {
    Add,
    Import,
}

pub struct HostAccessPanel {
    port: Box<dyn HostAccessPort>,
    fr: Frame<Act, FormKind>,
    trail: bool,
    target: Option<String>,
}

impl HostAccessPanel {
    pub fn new(port: Box<dyn HostAccessPort>) -> HostAccessPanel {
        HostAccessPanel { port, fr: Frame::new(), trail: false, target: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn trail_open(&self) -> bool {
        self.trail
    }

    fn mount(&mut self) -> Option<Mount> {
        let m = self.port.mounts();
        let r = m.get(self.fr.sel.min(m.len().saturating_sub(1))).cloned();
        if r.is_none() {
            self.fr.fail("No folder is shared. Press a to share one (read-only), or i to import files.");
        }
        r
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i;
            return;
        }
        if !self.port.enabled() {
            return;
        }
        match a {
            Act::Add => self.fr.open_form(ModalForm::new(A_FORM, "Share a folder of this computer").text("Folder", "", "inside your home folder, for example Documents").text("Name (optional)", "", "how it is listed: host:<name>").with_note("It is shared read-only. Hidden folders and everything outside your home folder stay out of reach."), FormKind::Add),
            Act::Import => self.fr.open_form(ModalForm::new(A_FORM, "Import files into your account").text("File or folder", "", "inside your home folder").with_note("Import copies the files into your account; the originals stay where they are."), FormKind::Import),
            Act::Trail => self.trail = !self.trail,
            Act::Mode => {
                let Some(m) = self.mount() else { return };
                let to = !m.write;
                match self.port.set_write(&m.name, to) {
                    Ok(()) => {
                        self.port.audit("host.mount.mode", &format!("host:{} {}", m.name, if to { "read-write" } else { "read-only" }));
                        self.fr.ok(format!("host:{} is now {}.", m.name, if to { "read-write: changes are made on the computer" } else { "read-only" }));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Convert => {
                let Some(m) = self.mount() else { return };
                self.fr.ask(Act::ConvertYes, "Convert to a copy", &format!("Copy everything in host:{} into your account and stop sharing the folder? The original stays on the computer.", m.name), "Copy", false);
                self.target = Some(m.name);
            }
            Act::Unlink => {
                let Some(m) = self.mount() else { return };
                self.fr.ask(Act::UnlinkYes, "Unlink", &format!("Stop sharing host:{}? Access ends at once; the folder itself is not touched.", m.name), "Unlink", true);
                self.target = Some(m.name);
            }
            Act::ConvertYes => {
                let Some(n) = self.target.take() else { return };
                match self.port.convert_to_copy(&n) {
                    Ok(()) => {
                        self.port.audit("host.mount.remove", &format!("host:{n} (converted to a copy)"));
                        self.fr.ok(format!("host:{n} is now a copy inside your account."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::UnlinkYes => {
                let Some(n) = self.target.take() else { return };
                match self.port.unlink(&n) {
                    Ok(()) => {
                        self.port.audit("host.mount.remove", &format!("host:{n}"));
                        self.fr.ok(format!("host:{n} is no longer shared."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Row(_) => {}
        }
    }

    fn submit(&mut self, k: FormKind, f: ModalForm) {
        let path = f.value(0).trim().to_string();
        let name = if k == FormKind::Add { f.value(1).trim().to_string() } else { String::new() };
        if path.is_empty() {
            return self.fr.refuse(k, f, "Write the folder.");
        }
        match k {
            FormKind::Add => match self.port.share(&path, &name) {
                Ok(m) => {
                    self.port.audit("host.mount.add", &format!("host:{} {} read-only", m.name, m.path));
                    self.fr.ok(format!("host:{} is shared read-only.", m.name));
                }
                Err(e) => self.fr.refuse(k, f, &e),
            },
            FormKind::Import => match self.port.import(&path) {
                Ok(n) => {
                    self.port.audit("host.import", &format!("{n} files"));
                    self.fr.ok(format!("Imported {n} file{}.", if n == 1 { "" } else { "s" }));
                }
                Err(e) => self.fr.refuse(k, f, &e),
            },
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        if !self.port.enabled() {
            let y = ink.section(c, 0.0, 0.0, w, "Not available here");
            return ink.para(c, 0.0, y, w, &self.port.unavailable_text(), TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = ink.section(c, 0.0, y, w, "What you are allowing");
        for l in [format!("Host files lets IYAKKI use files from the computer this window runs on ({}), only what you choose:", self.port.home()), "Import copies files into your account. A shared folder is read in place, read-only unless you turn writing on.".to_string(), "Hidden folders and everything outside your home folder stay out of reach. Stopping a share ends access at once.".to_string()] {
            y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        for (l, a, p) in [("Add folder", Act::Add, true), ("Import files", Act::Import, false), ("Change mode", Act::Mode, false), ("Convert to copy", Act::Convert, false), ("Unlink", Act::Unlink, false), (if self.trail { "Show folders" } else { "Audit trail" }, Act::Trail, false)] {
            let id = self.fr.reg(a);
            b.push((l.into(), id, p));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if self.trail {
            y = ink.section(c, 0.0, y, w, "Audit trail: host files");
            let lines: Vec<String> = self.port.trail().into_iter().take(40).collect();
            if lines.is_empty() {
                y = ink.para(c, 0.0, y, w, "Nothing yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            }
            for l in lines {
                y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Text, TextStyle::Mono);
            }
            return y;
        }
        y = ink.section(c, 0.0, y, w, "Shared folders");
        let mounts = self.port.mounts();
        if mounts.is_empty() {
            return ink.para(c, 0.0, y, w, "No folder is shared. Press a to share one (read-only), or i to import files.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.fr.sel.min(mounts.len() - 1);
        for (i, m) in mounts.iter().enumerate() {
            let size = if !m.available { "folder not available".to_string() } else { m.size.clone().unwrap_or_else(|| "counting...".into()) };
            let id = self.fr.reg(Act::Row(i));
            let line = format!("host:{} \u{b7} {} \u{b7} {size} [{}, {}]", m.name, m.path, if m.write { "read-write" } else { "read-only" }, if m.available { "available" } else { "unplugged or moved" });
            y = ink.tap(c, 0.0, y, w, &line, if m.available { if m.write { Tone::Warn } else { Tone::Good } } else { Tone::Bad }, id, Some(i == sel));
        }
        y + ink.m.gap(Space::Sm)
    }
}

impl SettingsPanel for HostAccessPanel {
    fn id(&self) -> &'static str {
        "hostaccess"
    }
    fn title(&self) -> String {
        "Host access".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "HostAccessPort"
    }
    fn summary(&self) -> Option<String> {
        Some(if self.port.enabled() { format!("{} shared folder(s)", self.port.mounts().len()) } else { "Not available in this window".into() })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("host_files_status", "List the folders of the host computer shared with this account, their mode and whether they can be reached. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => {
                if self.trail {
                    self.trail = false;
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Tick | Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.port.mounts().len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Char(c) => {
                        let a = match c {
                            'a' => Act::Add,
                            'i' => Act::Import,
                            'm' => Act::Mode,
                            'c' => Act::Convert,
                            'u' => Act::Unlink,
                            'l' => Act::Trail,
                            _ => return Flow::Stay,
                        };
                        self.act(a);
                    }
                    other => self.fr.scroll_key(other),
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}

//! Settings -> Memory as a `SettingsPanel` (deep link `tab:memory`): compressed memory (zram), the compressor, swappiness, an optional swap file, zswap, the
//! experimental compressed-memory switch and the two boot-order developer options. The page shows the machine's memory figures and the settings as they
//! will be at the next boot. "Preview" says what applying would change; "Apply now" asks first, then reconfigures the running system in the background (read on
//! the heartbeat); "Save for next boots" writes the machine's `system.conf`. Settings fixed by a kernel boot option are shown as locked and refused. A window on
//! someone's computer only looks. Administrators only; audited as `memory.apply` and `memory.save`. Keys: `z c w f` the four settings, `x` zswap, `e`
//! experimental, `o` record boot order, `b` read ahead, `p` preview, `y` apply now, `v` save, `r` read again.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::Ink as SInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{MemField, MemoryPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "memory ram zram swap swappiness zswap compressed compressor zstd lz4 swap file pressure out of memory slow boot order prefetch";

const A_FORM: u32 = 2000;
const K_APPLY: u8 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Field(MemField),
    Zswap,
    Experimental,
    Record,
    Prefetch,
    Preview,
    Apply,
    Save,
    Again,
}

pub struct MemoryPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn MemoryPort>,
    status: Option<(bool, String)>,
}

impl MemoryPanel {
    pub fn new(port: Box<dyn MemoryPort>) -> MemoryPanel {
        MemoryPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

fn field_of(k: u8) -> MemField {
    match k {
        0 => MemField::Zram,
        1 => MemField::Algo,
        2 => MemField::Swappiness,
        _ => MemField::Swapfile,
    }
}

fn kind_of(f: MemField) -> u8 {
    match f {
        MemField::Zram => 0,
        MemField::Algo => 1,
        MemField::Swappiness => 2,
        MemField::Swapfile => 3,
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn poll(&mut self) {
        if let Some(r) = self.port.apply_result() {
            self.port.reload();
            match r {
                Ok(m) => self.say(true, m),
                Err(e) => self.say(false, e),
            }
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        if a == Act::Again {
            self.port.reload();
            return self.say(true, "Memory figures read again.");
        }
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Memory");
            return self.say(false, "Only administrators can change this.");
        }
        if !self.port.writable() {
            return self.say(false, "Memory settings can only be changed on the IYAKKI computer itself.");
        }
        let r = match a {
            Act::Field(f) => match self.port.form(f) {
                Ok(s) => {
                    m.open_form(kind_of(f), ModalForm::new(A_FORM, &s.title).text(&s.label, &s.init, &s.hint));
                    return;
                }
                Err(e) => Err(e),
            },
            Act::Zswap => self.port.toggle_zswap(),
            Act::Experimental => self.port.toggle_experimental(),
            Act::Record => self.port.toggle_boot(true),
            Act::Prefetch => self.port.toggle_boot(false),
            Act::Preview => Ok(self.port.preview()),
            Act::Apply => match self.port.apply_check() {
                Ok(lines) => {
                    m.ask(K_APPLY, "Apply now", &format!("Apply to the running system now?\n\n{}\n\nThis does not change what happens at the next boot; use Save for that.", lines.join("\n")), "Apply now", true);
                    return;
                }
                Err(e) => Err(e),
            },
            Act::Save => match self.port.save() {
                Ok(d) => {
                    self.port.audit(&d.action, &d.detail);
                    Ok(d.said)
                }
                Err(e) => Err(format!("Could not save: {e}")),
            },
            Act::Again => return,
        };
        match r {
            Ok(s) => self.say(true, s),
            Err(e) => self.say(false, e),
        }
    }

    /// F-SDK-2900: the memory settings as lines, as the page shows them.
    fn status_words(&self) -> String {
        let f = self.port.facts();
        let mut out: Vec<String> = f
            .rows
            .iter()
            .map(|r| match &r.locked {
                Some(o) => format!("{}: {} (locked by boot option {o})", r.label, r.value),
                None => format!("{}: {}", r.label, r.value),
            })
            .collect();
        out.push(if f.dirty { "Changed here, not applied or saved yet.".into() } else { "Same as the saved settings.".into() });
        out.extend(f.report.iter().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")));
        out.join("\n")
    }

    /// F-SDK-2900: set the zram size, the compressor, swappiness, the swap file and/or zswap as the page's forms and the `x` key do (the same port
    /// checks refuse what the forms refuse). Nothing is applied or saved here: the page's own Preview, Apply and Save keep their question and audit line.
    fn set_by_tool(&mut self, a: &Args) -> Result<String, String> {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Memory");
            return Err("Only administrators can change this.".into());
        }
        if !self.port.writable() {
            return Err("Memory settings can only be changed on the IYAKKI computer itself.".into());
        }
        let swappiness = a.uint("swappiness").map(|n| n.to_string());
        let wants = [(MemField::Zram, a.str("zram").map(str::to_string)), (MemField::Algo, a.str("algo").map(str::to_string)), (MemField::Swappiness, swappiness), (MemField::Swapfile, a.str("swapfile").map(str::to_string))];
        let zswap = a.bool("zswap");
        if wants.iter().all(|(_, v)| v.is_none()) && zswap.is_none() {
            return Err("Say what to change: zram, algo, swappiness, swapfile and/or zswap.".into());
        }
        let mut said = Vec::new();
        for (f, v) in wants {
            if let Some(v) = v {
                said.push(self.port.submit(f, &v)?);
            }
        }
        if let Some(on) = zswap {
            let now = self.port.facts().rows.iter().any(|r| r.label.eq_ignore_ascii_case("zswap") && r.value == "on");
            if now != on {
                said.push(self.port.toggle_zswap()?);
            }
        }
        Ok(if said.is_empty() { "Nothing to change: it is as asked.".into() } else { said.pop().unwrap_or_default() })
    }

    fn applied(&mut self) {
        match self.port.apply() {
            Ok(d) => {
                self.port.audit(&d.action, &d.detail);
                self.say(true, "Applying...");
            }
            Err(e) => self.say(false, e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        if let Some(b) = self.port.applying() {
            y = ink.para(c, 0.0, y, w, &format!("{b}..."), TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        if !self.port.writable() {
            y = ink.para(c, 0.0, y, w, "A desktop window shows the memory of the computer it runs on, read-only. Settings are changed on the IYAKKI system itself.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        for r in &f.rows {
            let v = match &r.locked {
                Some(o) => format!("{}   locked by boot option {o}", r.value),
                None => r.value.clone(),
            };
            y = ink.kv(c, 0.0, y, w, &r.label, &v, if r.locked.is_some() { Tone::Warn } else { Tone::Text });
        }
        y = ink.para(c, 0.0, y, w, if f.dirty { "Changed here, not applied or saved yet." } else { "Same as the saved settings." }, TypeRole::Small, if f.dirty { Tone::Warn } else { Tone::Muted }, TextStyle::Regular);
        let sink = SInk { th: ink.th, m: ink.m };
        let r = |t: &str, sub: &str, a: Act, acts: &mut Acts<Act>| SRow::new(t, sub, Control::Chevron, acts.reg(a));
        let settings = vec![
            r("Zram", "Compressed memory: auto, off or a size.", Act::Field(MemField::Zram), acts),
            r("Algorithm", "How the memory is compressed.", Act::Field(MemField::Algo), acts),
            r("Swappiness", "How eagerly memory moves to swap.", Act::Field(MemField::Swappiness), acts),
            r("Swap file", "On the data disk; no hibernation.", Act::Field(MemField::Swapfile), acts),
            r("zswap", "A compressed cache in front of the swap.", Act::Zswap, acts),
            r("Experimental", "Settings that are still being tried.", Act::Experimental, acts),
            r("Record boot order", "Remember what starts first.", Act::Record, acts),
            r("Read ahead", "Load what is needed before it is asked for.", Act::Prefetch, acts),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Change the settings", settings));
        let apply = vec![
            r("Preview", "Show what would change. Nothing changes yet.", Act::Preview, acts),
            r("Apply now", "To the running system.", Act::Apply, acts),
            r("Save for next boots", "Used from the next boot.", Act::Save, acts),
            r("Read again", "Look at the machine again.", Act::Again, acts),
        ];
        y = rows::draw(sink, c, 0.0, y, w, &Group::new("Apply and save", apply));
        if !f.preview.is_empty() {
            y = ink.para(c, 0.0, y, w, "If applied:", TypeRole::Small, Tone::Good, TextStyle::Bold);
            for l in &f.preview {
                y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Text, TextStyle::Mono);
            }
        }
        for l in &f.report {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Text, TextStyle::Mono);
        }
        y
    }
}

impl SettingsPanel for MemoryPanel {
    fn id(&self) -> &'static str {
        "memory"
    }
    fn title(&self) -> String {
        "Memory".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "MemoryPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.facts().report.first().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the status and the set of the memory settings run here. The experimental switch and the two boot-order options are stateful flips whose
    /// state this page's port does not read back, so a tool could not tell "on" from "off" for them: they stay with the core's own tools, said in words.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "memory_settings_status" => Ok(self.st.status_words()),
            "memory_settings_set" => self.st.set_by_tool(&Args::parse(args_json)?),
            "compressed_memory_status" | "compressed_memory_set" | "boot_speed_status" | "boot_speed_set" => Err("This page cannot read that switch back, so the core's own tool of the same name answers it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("memory_settings_status", "Say the compressed memory, compressor, swappiness, swap file and zswap settings and the memory figures. Changes nothing.", none, false),
            ToolSpec::new("memory_settings_set", "Change the zram size, compressor, swappiness, swap file or zswap (administrators); used from the next start.", r#"{"type":"object","properties":{"zram":{"type":"string"},"algo":{"type":"string"},"swappiness":{"type":"integer"},"swapfile":{"type":"string"},"zswap":{"type":"boolean"}}}"#, true),
            ToolSpec::new("compressed_memory_status", "Say whether the experimental compressed-memory switch is on. Changes nothing.", none, false),
            ToolSpec::new("compressed_memory_set", "Switch the experimental compressed-memory plan on or off (administrators).", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
            ToolSpec::new("boot_speed_status", "Say whether the boot-order record and the read-ahead are on. Changes nothing.", none, false),
            ToolSpec::new("boot_speed_set", "Switch the boot-order record or the read-ahead (administrators).", r#"{"type":"object","properties":{"record":{"type":"boolean"},"prefetch":{"type":"boolean"}}}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, f) => match self.st.port.submit(field_of(k), &f.value(0)) {
                    Ok(m) => self.st.say(true, m),
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(_) => self.st.applied(),
                Out::No(_) | Out::None | Out::Picked(..) => {}
            }
            return Flow::Stay;
        }
        let key = |c: char| match c {
            'z' => Some(Act::Field(MemField::Zram)),
            'c' => Some(Act::Field(MemField::Algo)),
            'w' => Some(Act::Field(MemField::Swappiness)),
            'f' => Some(Act::Field(MemField::Swapfile)),
            'x' => Some(Act::Zswap),
            'e' => Some(Act::Experimental),
            'o' => Some(Act::Record),
            'b' => Some(Act::Prefetch),
            'p' => Some(Act::Preview),
            'y' => Some(Act::Apply),
            'v' => Some(Act::Save),
            'r' => Some(Act::Again),
            _ => None,
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char(c)) if key(*c).is_some() => {
                if let Some(a) = key(*c) {
                    self.st.act(a, &mut self.modals);
                }
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}

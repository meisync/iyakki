//! Settings -> Setup steps as a `SettingsPanel` (deep link `tab:wizard`; reached from System update): the setup steps an app brought, answered on a screen. Each
//! question step is a form (a secret is typed in a masked field and goes to the port as a [`Secret`], never in the chat, an audit line or the display list); a
//! step that runs checks or moves data first shows what it will do and waits for a yes; the summary waits for a yes; a failure says why and the setup stays
//! waiting. Esc on a question cancels the run. The rules are the engine's, behind [`WizardPort`]; the steps run in the port and the page reads the result on
//! every beat. Key `w` opens the first waiting setup (or picks up the one already running, for example one started in the chat), Esc leaves.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{Secret, WizOutcome, WizStep, WizValue, WizardPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "setup wizard steps app install questions answer finish waiting configure first run";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Start,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Form,
    Run,
    Finish,
}

pub struct WizardPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn WizardPort>,
    status: Option<(bool, String)>,
    running: bool,
    open: Option<iyakki_settings_panel::Open>,
}

impl WizardPanel {
    pub fn new(port: Box<dyn WizardPort>) -> WizardPanel {
        WizardPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, running: false, open: None } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    /// Show what the run is at: a question, the steps about to run, the summary, or how it ended.
    fn sync(&mut self, m: &mut Modals<Kind>) {
        let Some(step) = self.port.step() else { return };
        match step {
            WizStep::Form { app, title, fields } => {
                let mut f = ModalForm::new(A_FORM, &format!("Setup of {app}{}", if title.is_empty() { String::new() } else { format!(": {title}") }));
                for fl in &fields {
                    let label = format!("{}{}", fl.label, if fl.required { "" } else { " (optional)" });
                    f = match fl.kind.as_str() {
                        "secret" => f.secret(&label, &fl.help),
                        "choice" => {
                            let labels: Vec<&str> = fl.choices.iter().map(|(_, l)| l.as_str()).collect();
                            let at = fl.choices.iter().position(|(v, _)| *v == fl.value).unwrap_or(0);
                            f.choice(&label, &labels, at, &fl.help)
                        }
                        "toggle" => f.choice(&label, &["off", "on"], usize::from(fl.value == "true" || fl.value == "on"), &fl.help),
                        _ => f.text(&label, &fl.value, &fl.help),
                    };
                    if fl.required && fl.kind != "choice" && fl.kind != "toggle" {
                        f = f.required();
                    }
                }
                m.open_form(Kind::Form, f);
            }
            WizStep::Working { app, steps } => {
                let list = if steps.is_empty() { "an automatic step".to_string() } else { steps.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n") };
                m.ask(Kind::Run, "Run the setup", &format!("The setup of {app} will now run:\n{list}\nEsc leaves it waiting; open Setup steps again to come back."), "Run", false);
            }
            WizStep::Summary { app, title, text } => m.ask(Kind::Finish, &format!("{app}: {title}"), &format!("{text}\nPress the button when you have read it."), "Done", false),
            WizStep::Finished { app, outcome } => match outcome {
                WizOutcome::Done { more } => self.say(true, format!("The setup of {app} is finished.{}", if more > 0 { format!(" {more} more waiting.") } else { String::new() })),
                WizOutcome::Failed(e) => self.say(false, format!("The setup of {app} stopped: {e}. It stays waiting; fix that and open it again.")),
                WizOutcome::Cancelled => self.say(true, format!("The setup of {app} was cancelled; it stays waiting (open it again to start over).")),
            },
        }
    }

    fn start(&mut self, m: &mut Modals<Kind>) {
        if self.running {
            return self.say(false, "Another operation is still running. Open the setup again when it has finished.");
        }
        match self.port.open() {
            Ok(()) => self.sync(m),
            Err(e) => self.say(self.port.waiting().is_empty() && e.starts_with("No setup"), e),
        }
    }

    fn submit(&mut self, f: &ModalForm) -> Result<(), String> {
        let Some(WizStep::Form { fields, .. }) = self.port.step() else { return Ok(()) };
        let mut values: Vec<(String, WizValue)> = Vec::new();
        for (i, fl) in fields.iter().enumerate() {
            let v = match fl.kind.as_str() {
                "secret" => WizValue::Secret(Secret::new(&f.raw(i))),
                "choice" => WizValue::Text(fl.choices.get(f.choice_of(i)).map(|(v, _)| v.clone()).unwrap_or_default()),
                "toggle" => WizValue::Bool(f.choice_of(i) == 1),
                _ => WizValue::Text(f.value(i)),
            };
            values.push((fl.id.clone(), v));
        }
        self.port.audit("wizard.answer", &format!("{} field(s)", values.len()));
        self.port.answer(&values).map_err(|errs| {
            errs.iter()
                .map(|(id, m)| match fields.iter().find(|x| &x.id == id) {
                    Some(x) => format!("{}: {m}", x.label),
                    None => m.clone(),
                })
                .collect::<Vec<_>>()
                .join("; ")
        })
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Setup steps an app brought when it was installed or updated. Questions are answered here; a secret is typed here in a masked field, never in the chat. A step that checks or moves data shows what it will do and waits for your yes.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if self.running {
            y = ink.para(c, 0.0, y, w, "Running the setup steps...", TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if self.port.available() {
            b.push(("Answer the setup steps".into(), acts.reg(Act::Start), true));
        }
        b.push(("Back to System update".into(), acts.reg(Act::Back), false));
        y = ink.buttons(c, 0.0, y, w, &b);
        let waiting = self.port.waiting();
        if waiting.is_empty() {
            return ink.para(c, 0.0, y, w, "No setup is waiting.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        y = ink.section(c, 0.0, y, w, "Setup steps waiting");
        for t in &waiting {
            y = ink.para(c, 0.0, y, w, t, TypeRole::Small, Tone::Text, TextStyle::Regular);
        }
        y
    }
}

impl SettingsPanel for WizardPanel {
    fn id(&self) -> &'static str {
        "wizard"
    }
    fn title(&self) -> String {
        "Setup steps".into()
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
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "WizardPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.st.port.waiting().len();
        (n > 0).then(|| format!("{n} setup step(s) waiting"))
    }
    fn take_open(&mut self) -> Option<iyakki_settings_panel::Open> {
        self.st.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("wizard_pending", "List the setup steps that wait for the person. Changes nothing.", none, false),
            ToolSpec::new("wizard_start", "Open one waiting setup so it can be answered (here or in the chat). Asks first.", r#"{"type":"object","properties":{"app":{"type":"string"},"wizard":{"type":"string"}},"required":["app","wizard"]}"#, true),
            ToolSpec::new("wizard_answer", "Answer the question step that is shown; a secret is never taken in the chat, the person types it on their screen. Asks first.", r#"{"type":"object","properties":{"values":{"type":"object"}},"required":["values"]}"#, true),
            ToolSpec::new("wizard_continue", "Go on to the next step of the running setup (a step that checks or moves data asks first).", none, true),
            ToolSpec::new("wizard_cancel", "Cancel the running setup; it stays waiting.", none, false),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            if self.st.running {
                if let Some(r) = self.st.port.poll() {
                    self.st.running = false;
                    match r {
                        Ok(()) => self.st.sync(&mut self.modals),
                        Err(e) => self.st.say(false, e),
                    }
                }
            }
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(&f) {
                    Ok(()) => {
                        f.clear_secrets();
                        self.st.sync(&mut self.modals);
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(Kind::Run) => match self.st.port.run_steps() {
                    Ok(()) => self.st.running = true,
                    Err(e) => self.st.say(false, e),
                },
                Out::Yes(Kind::Finish) => match self.st.port.finish() {
                    Ok(()) => self.st.sync(&mut self.modals),
                    Err(e) => self.st.say(false, e),
                },
                Out::Yes(Kind::Form) => {}
                Out::No(Kind::Form) => {
                    self.st.port.cancel();
                    self.st.say(true, "The setup was cancelled. Nothing it would have checked or moved was run; it stays waiting.");
                }
                Out::No(_) => self.st.say(true, "The setup stays waiting."),
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('w')) => self.st.start(&mut self.modals),
            other => match self.shell.event(other) {
                Some(Act::Start) => self.st.start(&mut self.modals),
                Some(Act::Back) => self.st.open = Some(iyakki_settings_panel::Open::Tab("updates".into())),
                None => {}
            },
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}

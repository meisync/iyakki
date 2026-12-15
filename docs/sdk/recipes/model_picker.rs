use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::Choice;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modelpicker::{ModelPicker, Pick};
use iyakki_ui_sdk::modelpickercfg::{Kind, ModelPickerConfig, SmartAgent};

const PICKER: u32 = 300; // the picker owns PICKER .. PICKER + modelpicker::ACTIONS

/// A chat window's chooser: the Auto row (the router picks), the smart agents with their models folded under them, and the models.
pub fn chat_config() -> ModelPickerConfig {
    ModelPickerConfig::default()
        .with_title("Choose the model for the next message")
        .with_kinds(&[Kind::Auto, Kind::Agents, Kind::Models])
        .with_router(true, &["default"])
        .add_agent(SmartAgent::claude_code())
        .add_agent(SmartAgent::copilot().disabled("Sign in to GitHub Copilot in Settings first"))
}

/// A settings page's chooser: the models only, with no default row of its own and no row that opens Settings (it is already there).
pub fn settings_config() -> ModelPickerConfig {
    ModelPickerConfig::default().with_kinds(&[Kind::Models]).settings(false)
}

fn choices() -> Vec<Choice> {
    vec![
        Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() },
        Choice { id: "claude/sonnet".into(), label: "Claude \u{b7} Sonnet 5.5".into(), provider: "Claude".into(), name: "Sonnet 5.5".into(), context: 200_000, cost: "$3 per million".into(), sign_in: false },
        Choice { id: "gpt/mini".into(), label: "GPT \u{b7} Mini".into(), provider: "GPT".into(), name: "Mini".into(), context: 128_000, ..Default::default() },
    ]
}

/// The app keeps the picker and the pick. The core's choices come from the app's own port in a real app; here they are fixed.
pub struct PickerApp {
    pub picker: ModelPicker,
    pub picked: Option<Pick>,
}

impl PickerApp {
    pub fn new(cfg: ModelPickerConfig) -> PickerApp {
        let mut picker = ModelPicker::new(PICKER);
        picker.configure(cfg);
        picker.open(&choices(), 1);
        PickerApp { picker, picked: None }
    }

    pub fn chat() -> PickerApp {
        PickerApp::new(chat_config())
    }

    pub fn settings() -> PickerApp {
        PickerApp::new(settings_config())
    }
}

impl UiApp for PickerApp {
    fn id(&self) -> &'static str {
        "model-picker-demo"
    }
    fn title(&self) -> String {
        "Model picker".into()
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Action(a) => {
                self.picker.action(*a);
            }
            UiEvent::Key(k) => {
                self.picker.key(*k);
            }
            UiEvent::Text(t) => self.picker.text(t),
            UiEvent::Wheel(n) => self.picker.wheel(*n),
            _ => {}
        }
        // a pick comes back once; a several choice returns take_picks() instead
        if let Some(p) = self.picker.take_pick() {
            self.picked = Some(p);
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        if self.picker.is_open() {
            self.picker.draw(c, th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}

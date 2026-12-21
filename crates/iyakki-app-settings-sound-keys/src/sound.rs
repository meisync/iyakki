//! Settings, Sound: which output IYAKKI plays on (Automatic, or one device such as "HDMI: PDM-15T"), IYAKKI's own volume and mute, the microphone, a test
//! chime, the stereo test and the channel walk, the sound mixer, the browser's sound route, the highlight timing offset, the boost of a card and sending
//! all sound to Bluetooth headphones. The choices of the machine are an administrator's; the microphone and the tests are everyone's. Everything
//! goes through [`SoundPort`]; a test that runs says so and the test buttons wait for it.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::toolargs::Args;

use crate::kit::{Btn, Ev, Kit, Section, Spec, A_MODAL};
use crate::ports::{SoundInfo, SoundPort, MAX_BOOST_DB, VOLUME_MODES};
use crate::{AREA, GROUP};

enum Modal {
    None,
    /// The headphones to send all sound to (their addresses, in the order of the choice).
    Bluetooth(ModalForm, Vec<String>),
    /// Allow the T2 chip's built-in microphone: a question first, because that driver has frozen a whole Mac.
    T2(Dialog),
    /// "Did the second tone sound quieter?" for one card (its id) after the two tones were played.
    HwCheck(Dialog, String),
}

/// Beats between two looks at the port for a change made from outside.
const WATCH_EVERY: u32 = 8;

pub struct SoundPanel {
    port: Box<dyn SoundPort>,
    kit: Kit,
    modal: Modal,
    info: SoundInfo,
    /// Beats seen: the page reads the port again every few beats (KI-3961).
    beats: u32,
}

/// F-SDK-9976c: said when the core did not serve the sound and the hardware facts (the lists are empty because it did not answer).
const UNSERVED: &str = "The core did not answer, so the sound outputs and the paired Bluetooth speakers cannot be listed now. Choose Retry to ask again.";

impl SoundPanel {
    pub fn new(port: Box<dyn SoundPort>) -> SoundPanel {
        let info = port.info();
        let mut p = SoundPanel { port, kit: Kit::new(), modal: Modal::None, info, beats: 0 };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    pub fn modal_open(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }

    fn sync(&mut self) {
        let i = self.port.info();
        let mut outs = vec!["Automatic (follows what is connected)".to_string()];
        outs.extend(i.outputs.iter().map(|o| format!("{} \u{b7} {}", o.label, o.state)));
        let out_at = if i.output.is_empty() { 0 } else { 1 + i.outputs.iter().position(|o| o.key == i.output).unwrap_or(usize::MAX - 1) };
        let mut mics = vec!["Automatic".to_string()];
        mics.extend(i.mics.iter().map(|m| m.label.clone()));
        let mic_at = if i.mic.is_empty() { 0 } else { 1 + i.mics.iter().position(|m| m.id == i.mic).unwrap_or(usize::MAX - 1) };
        let mut adv = vec![
            Spec::switch("mixer", "Sound mixer", "Sounds from several apps can play together instead of one app at a time. It applies from the next sound.", i.mixer),
            Spec::switch("web_mix", "Browser sound through the mixer (experimental)", "Does nothing until the mixer is on; it applies the next time the web engine starts.", i.web_mix),
            Spec::switch("player", "Player: built-in (new) / aplay (old)", "On: IYAKKI's own player writes to the sound card itself, in the background. Off: the aplay program, as before. If the built-in player cannot open the card, aplay plays.", i.player_builtin),
            Spec::slider("offset", "Highlight timing offset", "Moves the lit word earlier (minus) or later (plus) against the sound.", -500, 500, 25, "ms", i64::from(i.highlight_offset_ms)),
        ];
        for b in &i.boost {
            adv.push(Spec::slider(&format!("boost:{}", b.id), &format!("Boost: {}", b.label), "Louder than the card's top level; loud sound may distort.", 0, MAX_BOOST_DB, 1, "dB", i64::from(b.db)));
        }
        for c in &i.controls {
            let modes: Vec<String> = VOLUME_MODES.iter().map(|m| (*m).to_string()).collect();
            adv.push(Spec::choices(&format!("volmode:{}", c.card_id), &format!("Volume control: {}", c.label), &format!("Now using {}. Automatic picks by itself; Hardware and Software are for a card that does not follow the rule.", c.using), modes, c.mode.min(VOLUME_MODES.len() - 1)));
        }
        // one honest word on the way the volume is applied: the card's own control, or IYAKKI's software volume in front of everything
        let how = if i.controls.iter().any(|c| c.using.contains("hardware")) { "by the card" } else { "in software" };
        let mut sections = vec![
            Section::new("Output and volume", vec![
                Spec::choices("output", "Sound output", "Automatic follows what is connected.", outs, out_at),
                Spec::slider("volume", "IYAKKI volume", &format!("The one master volume, also for web pages in the Browser: applied {how}. The volume keys and the Devices popover change it too."), 0, 100, 5, "%", i64::from(i.volume_pct)),
                Spec::switch("muted", "Mute", "Silences IYAKKI's sound.", i.muted),
            ]),
            Section::new("Microphone", vec![Spec::choices("mic", "Microphone", "Also for web pages in the Browser.", mics, mic_at)]),
        ];
        if !i.cards.is_empty() {
            let mut rows = Vec::new();
            for c in &i.cards {
                rows.push(Spec::slider(&format!("card:{}", c.index), &format!("{} ({})", c.label, c.control), "The card's own mixer; IYAKKI's volume above is separate.", 0, 100, 5, "%", i64::from(c.percent)));
                rows.push(Spec::switch(&format!("cardmute:{}", c.index), &format!("Mute {}", c.label), "Silences this card only.", c.muted));
            }
            sections.push(Section::new("Sound cards", rows));
        }
        sections.push(Section::new("Advanced", adv));
        self.kit.set(sections);
        let wait = i.busy.is_some();
        let mut b = vec![
            Btn::new("test", "Play a test chime", true).when(!wait),
            Btn::new("mictest", "Test the microphone", false).when(!wait),
            Btn::new("stereo", "Stereo test", false).when(!wait),
            Btn::new("walk", "Channel walk", false).when(!wait),
        ];
        for c in &i.controls {
            b.push(Btn::new(&format!("hwcheck:{}", c.card_id), &format!("Does the hardware volume work? {}", c.label), false).when(!wait));
        }
        let served = self.port.served();
        if !served {
            b.push(Btn::new("retry", "Retry", false));
        }
        b.push(if i.bluetooth.active { Btn::new("bt_stop", "Stop sending sound to Bluetooth", false) } else { Btn::new("bt", "Send sound to Bluetooth", false).when(!i.bluetooth.sinks.is_empty()) });
        if let Some(on) = i.t2_mic {
            b.push(Btn::new("t2", if on { "Hide the built-in microphone" } else { "Allow the built-in microphone" }, false));
        }
        self.kit.set_buttons(b);
        let mut lead = vec![(i.output_line.clone(), Tone::Neutral)];
        if i.muted {
            lead.push(("IYAKKI sound is muted.".into(), Tone::Warn));
        }
        if let Some(w) = &i.busy {
            lead.push((format!("Busy: {w}."), Tone::Warn));
        }
        if !served {
            // F-SDK-9976c: a core that did not answer is not a computer with no output and no paired speaker
            lead.push((UNSERVED.into(), Tone::Warn));
        } else if i.outputs.is_empty() {
            lead.push(("No sound output was found.".into(), Tone::Warn));
        }
        self.kit.lead = lead;
        self.kit.tail = Vec::new();
        self.info = i;
    }

    fn refuse(&mut self, what: &str) {
        self.kit.say(format!("Only administrators can change {what}."), false);
    }

    fn change(&mut self, key: &str, v: i64) {
        let (signed, v) = (v, v.max(0));
        let admin = self.port.is_admin();
        let (audit, r): (Option<(&str, String)>, Result<String, String>) = match key {
            "mic" => {
                let id = if v == 0 { String::new() } else { self.info.mics.get(v as usize - 1).map(|m| m.id.clone()).unwrap_or_default() };
                (Some(("settings.sound.mic", if id.is_empty() { "automatic".into() } else { id.clone() })), self.port.set_mic(&id))
            }
            _ if !admin => {
                let what = match key {
                    "output" => "the sound output",
                    "volume" | "muted" => "the volume",
                    "mixer" => "the sound mixer",
                    "web_mix" => "the browser's sound route",
                    "player" => "the sound player",
                    k if k.starts_with("card:") || k.starts_with("cardmute:") => "the volume of a sound card",
                    k if k.starts_with("volmode:") => "the volume control",
                    "offset" => "the highlight timing offset",
                    _ => "the boost",
                };
                return self.refuse(what);
            }
            "output" => {
                let k = if v == 0 { String::new() } else { self.info.outputs.get(v as usize - 1).map(|o| o.key.clone()).unwrap_or_default() };
                (Some(("settings.sound.output", if k.is_empty() { "automatic".into() } else { k.clone() })), self.port.set_output(&k))
            }
            "volume" => (Some(("settings.sound.volume", v.to_string())), self.port.set_volume(v as u32)),
            "muted" => (Some(("settings.sound.volume", if v != 0 { "muted".into() } else { self.info.volume_pct.to_string() })), self.port.set_muted(v != 0)),
            "mixer" => (Some(("settings.sound.mixer", if v != 0 { "on" } else { "off" }.into())), self.port.set_mixer(v != 0)),
            "web_mix" => (Some(("settings.sound.web_mix", if v != 0 { "on" } else { "off" }.into())), self.port.set_web_mix(v != 0)),
            "player" => (Some(("settings.sound.player_engine", if v != 0 { "built-in" } else { "aplay" }.into())), self.port.set_player_builtin(v != 0)),
            "offset" => (Some(("settings.sound.highlight_offset", signed.to_string())), self.port.set_highlight_offset(signed as i32)),
            k if k.starts_with("card:") => {
                let card = k.trim_start_matches("card:").parse::<u32>().unwrap_or(u32::MAX);
                (Some(("settings.sound.card_volume", format!("card{card} {v}"))), self.port.set_card_volume(card, v as u32))
            }
            k if k.starts_with("cardmute:") => {
                let card = k.trim_start_matches("cardmute:").parse::<u32>().unwrap_or(u32::MAX);
                let now_muted = self.info.cards.iter().find(|c| c.index == card).is_some_and(|c| c.muted);
                if (v != 0) == now_muted {
                    return;
                }
                (Some(("settings.sound.card_volume", format!("card{card} {}", if v != 0 { "muted" } else { "unmuted" }))), self.port.toggle_card_mute(card))
            }
            k if k.starts_with("volmode:") => {
                let card = k.trim_start_matches("volmode:").to_string();
                let mode = (v as usize).min(VOLUME_MODES.len() - 1);
                (Some(("settings.sound.volume_control", format!("{card} {}", VOLUME_MODES[mode]))), self.port.set_volume_mode(&card, mode))
            }
            k if k.starts_with("boost:") => {
                let card = k.trim_start_matches("boost:").to_string();
                (Some(("settings.sound.boost", format!("{card} {v}"))), self.port.set_boost(&card, v as u32))
            }
            _ => return,
        };
        if r.is_ok() {
            if let Some((a, d)) = audit {
                self.port.audit(a, &d);
            }
        }
        self.kit.result(r);
    }

    fn button(&mut self, id: &str) {
        let admin = self.port.is_admin();
        match id {
            "test" => {
                let r = self.port.test_sound();
                if r.is_ok() {
                    self.port.audit("settings.sound.test", "default");
                }
                self.kit.result(r);
            }
            "mictest" => {
                let mic = self.info.mic.clone();
                let r = self.port.test_mic();
                if r.is_ok() {
                    self.port.audit("settings.sound.mic_test", if mic.is_empty() { "automatic" } else { &mic });
                }
                self.kit.result(r);
            }
            "stereo" | "walk" => {
                let walk = id == "walk";
                let r = self.port.test_pattern(walk);
                if r.is_ok() {
                    self.port.audit("settings.sound.pattern", if walk { "channel walk" } else { "stereo test" });
                }
                self.kit.result(r);
            }
            b if b.starts_with("hwcheck:") && !admin => {
                let _ = b;
                self.refuse("the volume control")
            }
            b if b.starts_with("hwcheck:") => {
                let card = b.trim_start_matches("hwcheck:").to_string();
                let r = self.port.start_hw_check(&card);
                if r.is_ok() {
                    self.port.audit("settings.sound.hwcheck", &card);
                }
                self.kit.result(r);
            }
            "bt" | "bt_stop" if !admin => self.refuse("where the computer's sound goes (Bluetooth headphones)"),
            "t2" if !admin => self.refuse("this"),
            "bt_stop" => {
                let r = self.port.bluetooth_stop();
                if r.is_ok() {
                    self.port.audit("settings.sound.bluetooth", "stop");
                }
                self.kit.result(r);
            }
            "retry" => self.sync(),
            "bt" if !self.port.served() => self.kit.say(UNSERVED, false),
            "bt" => {
                let sinks = self.info.bluetooth.sinks.clone();
                if sinks.is_empty() {
                    return self.kit.say("No headphones or speaker are paired: pair them in Settings -> Bluetooth first.", false);
                }
                let names: Vec<String> = sinks.iter().map(|s| format!("{}  [{}]", s.1, s.0)).collect();
                let o: Vec<&str> = names.iter().map(String::as_str).collect();
                self.modal = Modal::Bluetooth(ModalForm::new(A_MODAL, "Send the computer's sound to").with_note("Its own speakers go silent until you stop it.").choice("Headphones or speaker", &o, 0, "").with_submit("Send"), sinks.into_iter().map(|s| s.0).collect());
            }
            "t2" => match self.info.t2_mic {
                Some(true) => self.t2_set(false),
                Some(false) => self.modal = Modal::T2(Dialog::ask(A_MODAL, "Built-in microphone", "Allow the Mac's built-in microphone until the next restart? The T2 chip's sound driver has frozen a whole Mac when it recorded; the unsaved work of the programs running would be lost, and the Mac would need a restart.", "Allow", true)),
                None => self.kit.say("This computer has no T2 sound chip.", false),
            },
            _ => {}
        }
    }

    /// F-SDK-2900: what the page's last change said, as the answer of a tool (the refusal when it went wrong).
    fn tool_outcome(&self) -> Result<String, String> {
        match self.kit.status() {
            Some((t, true)) => Ok(t.to_string()),
            Some((t, false)) => Err(t.to_string()),
            None => Err("Nothing was changed.".into()),
        }
    }

    fn t2_set(&mut self, on: bool) {
        let r = self.port.set_t2_mic(on);
        if r.is_ok() {
            self.port.audit("settings.sound.t2mic", if on { "on" } else { "off" });
        }
        self.kit.result(r);
    }

    /// The two tones of a hardware check were played: ask which one was quieter (an administrator's question).
    fn poll_hw_check(&mut self) {
        if let Some((card, r)) = self.port.take_hw_check() {
            match r {
                Ok(m) => {
                    self.kit.say(m, true);
                    self.modal = Modal::HwCheck(Dialog::choose(A_MODAL, "Did the second tone sound quieter than the first?", &["Yes: the card's hardware volume works", "No: it does nothing, use IYAKKI's own volume", "Leave the setting as it is"]), card);
                }
                Err(e) => self.kit.say(e, false),
            }
        }
    }

    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        let m = std::mem::replace(&mut self.modal, Modal::None);
        match m {
            Modal::None => false,
            Modal::HwCheck(mut d, card) => {
                let r = match ev {
                    UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                    UiEvent::Key(k) => d.key(*k),
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(ans) if ans == "choice:0" || ans == "choice:1" => {
                        let quieter = ans == "choice:0";
                        let r = self.port.answer_hw_check(&card, quieter);
                        if r.is_ok() {
                            self.port.audit("settings.sound.volume_control", &format!("{card} {}", if quieter { "Hardware" } else { "Software" }));
                        }
                        self.kit.result(r);
                    }
                    DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Modal::HwCheck(d, card),
                }
                true
            }
            Modal::Bluetooth(mut f, addrs) => {
                let r = match ev {
                    UiEvent::Action(a) if f.owns(*a) => f.action(*a),
                    UiEvent::Key(k) => f.key(*k),
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Submit => {
                        let r = self.port.bluetooth_start(addrs.get(f.choice_of(0)).map(String::as_str).unwrap_or(""));
                        if r.is_ok() {
                            self.port.audit("settings.sound.bluetooth", "start");
                        }
                        self.kit.result(r);
                    }
                    FormEvent::Cancel => {}
                    _ => self.modal = Modal::Bluetooth(f, addrs),
                }
                true
            }
            Modal::T2(mut d) => {
                let r = match ev {
                    UiEvent::Action(a) if d.owns(*a) => d.action(*a),
                    UiEvent::Key(k) => d.key(*k),
                    // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                    UiEvent::Wheel(n) => {
                        d.wheel(*n);
                        DialogEvent::None
                    }
                    UiEvent::Gesture(g) => {
                        d.gesture(g);
                        DialogEvent::None
                    }
                    UiEvent::Pointer(p) => {
                        d.pointer(p);
                        DialogEvent::None
                    }
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::Answer(ans) if ans == "confirm" && self.port.is_admin() => self.t2_set(true),
                    DialogEvent::Answer(ans) if ans == "confirm" => self.refuse("this"),
                    DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Modal::T2(d),
                }
                true
            }
        }
    }

    /// The chat tools of the page (the names the assistant has today).
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("sound_output_status", "Say which sound output is in use and why, and list every output with its key.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("sound_output_set", "Choose the sound output by key (administrators); an empty key is Automatic; the person is asked.", "{\"type\":\"object\",\"properties\":{\"output\":{\"type\":\"string\"}},\"required\":[\"output\"]}", true),
            ToolSpec::new("sound_card_status", "List the sound cards that have a volume control with their level, mute and how their volume is controlled. Changes nothing.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("sound_card_volume_set", "Set the volume or the mute of one sound card's own mixer by its number (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"card\":{\"type\":\"integer\"},\"percent\":{\"type\":\"integer\"},\"muted\":{\"type\":\"boolean\"}},\"required\":[\"card\"]}", true),
            ToolSpec::new("sound_volume_control_set", "Choose how the volume of a card is controlled: automatic, hardware or software (administrators); the person is asked.", "{\"type\":\"object\",\"properties\":{\"card_id\":{\"type\":\"string\"},\"mode\":{\"type\":\"string\"}},\"required\":[\"card_id\",\"mode\"]}", true),
            ToolSpec::new("bluetooth_audio_status", "Say whether the computer's sound goes to Bluetooth headphones.", "{\"type\":\"object\",\"properties\":{}}", false),
        ]
    }
}

impl SettingsPanel for SoundPanel {
    fn id(&self) -> &'static str {
        "sound"
    }
    fn title(&self) -> String {
        "Sound".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "audio volume speaker mute loud quiet card output hdmi displayport usb headphones test sound"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "SoundPort"
    }
    fn summary(&self) -> Option<String> {
        Some(if self.info.muted { "muted".to_string() } else { format!("volume {}%", self.info.volume_pct) })
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        SoundPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the three readings, the choice of the output by its key and the volume or mute of one card, through the page's own `change` (same right, same
    /// audit line, same words). The volume control of a card goes through the hardware check on the page (two tones and a question), so a tool does not run it.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "sound_output_status" | "bluetooth_audio_status" if !self.port.served() => Ok(UNSERVED.to_string()),
            "sound_output_status" => {
                let i = &self.info;
                let outs: Vec<String> = i.outputs.iter().map(|o| format!("{} ({}, {})", o.label, o.key, o.state)).collect();
                Ok(format!("{} Outputs: {}.", i.output_line, if outs.is_empty() { "none".to_string() } else { outs.join("; ") }))
            }
            "sound_card_status" => {
                let c: Vec<String> = self.info.cards.iter().map(|c| format!("card {}: {} ({}) {}%{}", c.index, c.label, c.control, c.percent, if c.muted { ", muted" } else { "" })).collect();
                Ok(if c.is_empty() { "No sound card with a volume control of its own.".to_string() } else { c.join("\n") })
            }
            "bluetooth_audio_status" => {
                let b = &self.info.bluetooth;
                let names: Vec<&str> = b.sinks.iter().map(|s| s.1.as_str()).collect();
                Ok(if b.active { format!("Sound is going to a Bluetooth device. Paired: {}.", names.join(", ")) } else if names.is_empty() { "Sound is not going to a Bluetooth device and none is paired.".to_string() } else { format!("Sound is not going to a Bluetooth device. Paired: {}.", names.join(", ")) })
            }
            "sound_output_set" => {
                if !self.port.is_admin() {
                    return Err("Only administrators change the sound output.".into());
                }
                let key = Args::parse(args_json)?.str("key").ok_or("Say the output's key (an empty key is Automatic).")?.trim().to_string();
                let at = if key.is_empty() { 0 } else { self.info.outputs.iter().position(|o| o.key == key).map(|i| i as i64 + 1).ok_or_else(|| format!("There is no output with the key {key}. The keys are {}.", self.info.outputs.iter().map(|o| o.key.as_str()).collect::<Vec<_>>().join(", ")))? };
                if self.info.output == key {
                    return Ok("That output is already chosen.".into());
                }
                self.kit.clear_status();
                self.change("output", at);
                self.sync();
                self.tool_outcome()
            }
            "sound_card_volume_set" => {
                if !self.port.is_admin() {
                    return Err("Only administrators change the volume of a sound card.".into());
                }
                let a = Args::parse(args_json)?;
                let card = a.uint("card").ok_or("Say the card number (see sound_card_status).")? as u32;
                let Some(now) = self.info.cards.iter().find(|c| c.index == card).cloned() else { return Err(format!("There is no sound card number {card} with a volume control of its own.")) };
                self.kit.clear_status();
                match (a.uint("percent"), a.bool("muted")) {
                    (Some(p), _) if p <= 100 => self.change(&format!("card:{card}"), p as i64),
                    (Some(_), _) => return Err("The volume goes from 0 to 100 percent.".into()),
                    (None, Some(m)) if m == now.muted => return Ok("The card is already like that.".into()),
                    (None, Some(m)) => self.change(&format!("cardmute:{card}"), i64::from(m)),
                    (None, None) => return Err("Say percent (0 to 100) or muted (true or false).".into()),
                }
                self.sync();
                self.tool_outcome()
            }
            "sound_volume_control_set" => Err("The volume control of a card goes through the hardware check on the page (two tones and a question), so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modal_event(ev) {
            self.sync();
            return Flow::Stay;
        }
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) => self.button(&b),
            Ev::None => {}
        }
        if matches!(ev, UiEvent::Tick) {
            self.poll_hw_check();
            // a setting changed through the core from outside this program (`dev config set sound.volume`, another screen) shows here
            // within a second or two, and the next click starts from it instead of overwriting it (KI-3961)
            self.beats = self.beats.wrapping_add(1);
            if self.beats % WATCH_EVERY == 0 && matches!(self.modal, Modal::None) && self.port.info() != self.info {
                self.sync();
            }
        }
        // a test that runs ends by itself: read the port at the beat while one is running
        if matches!(ev, UiEvent::Resized | UiEvent::Action(_) | UiEvent::Key(_)) || (matches!(ev, UiEvent::Tick) && self.info.busy.is_some()) {
            self.sync();
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |_, _, _| 0.0);
        let area = Rect::new(0.0, 0.0, w, h);
        match &self.modal {
            Modal::None => {}
            Modal::Bluetooth(f, _) => f.draw(canvas, cx.colors(), &cx.metrics(), area),
            Modal::T2(d) => d.draw(canvas, cx.colors(), &cx.metrics(), area),
            Modal::HwCheck(d, _) => d.draw(canvas, cx.colors(), &cx.metrics(), area),
        }
    }
}

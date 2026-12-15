//! The rows of the Network, Display and Sound pages, made from plain facts. No drawing and no machine access: the pane reads the facts through
//! the ports and these functions turn them into rows, so they are tested against facts written by hand.

use crate::types::*;
use iyakki_shared::voicedesk::{Mic, T2Mic};

/// Everything the pages need, read once and reused for two seconds.
pub(crate) struct Facts {
    pub links: Vec<NetLink>,
    pub ips: Vec<(String, String)>,
    pub radios: Vec<Radio>,
    /// A Wi-Fi card is in the machine but has no driver here: the sentence.
    pub bcm_nodriver: Option<String>,
    pub screen: ScreenFacts,
    pub cards: Vec<CardFacts>,
    pub sound: SoundState,
    pub mac: Vec<MacRow>,
    pub needs_firmware: bool,
    pub cs8409: Option<String>,
    pub mics: Vec<Mic>,
    pub mic_t2: T2Mic,
    /// F-SDK-9976a: the core did not serve the network facts (links, radios, private addresses) / the sound facts (cards, outputs): the page says so, never "not found".
    pub net_unserved: bool,
    pub sound_unserved: bool,
    /// F-SDK-9976b: the displays and backlights were not served.
    pub display_unserved: bool,
}

fn onoff(on: bool) -> (&'static str, Color) {
    if on { ("ON", OK) } else { ("OFF", DIM) }
}

/// The private MAC address row of one adapter: what is chosen, the hardware address, the one in use now.
fn mac_row(i: &MacRow, host: bool) -> DevRow {
    let now = format!("now {}{}", i.current, if i.locally_administered { " · locally administered" } else { "" });
    if host {
        return DevRow::new(format!("Private MAC · {}", i.iface), format!("{now} · managed by the host operating system"), Target::Nothing).chip("host", DIM);
    }
    let sub = format!("{} · hardware {} · {now}", i.mode.key(), i.permanent.as_deref().unwrap_or("unknown"));
    let (label, col) = match i.mode {
        MacChoice::Off => ("MAC OFF", DIM),
        MacChoice::PerNetwork => ("PER NETWORK", OK),
        MacChoice::Random => ("RANDOM", OK),
    };
    DevRow::new(format!("Private MAC · {}", i.iface), sub, Target::Mac(i.iface.clone(), i.kind)).chip(label, col).chip(if i.private { "private" } else { "hardware" }, if i.private { OK } else { DIM })
}

/// What a page says when the core did not serve its facts: one row, not actionable, with a chip that says so and never "not found".
fn unserved_row(title: &str, what: &str) -> Vec<DevRow> {
    vec![DevRow::new(title, format!("The core did not answer: {what}. Open the page again to try once more."), Target::Nothing).chip("no answer", WARN)]
}

pub(crate) fn network_rows(s: &Facts, host: bool) -> Vec<DevRow> {
    if s.net_unserved {
        return unserved_row("Network", "this page cannot read the network adapters, the radio switches and the private addresses");
    }
    let mut rows = Vec::new();
    let ip_of = |n: &str| s.ips.iter().find(|(i, _)| i == n).map(|(_, a)| a.clone());
    let eth: Vec<_> = s.links.iter().filter(|l| l.kind == NetKind::Ethernet).collect();
    for l in &eth {
        let state = if !l.up { "off".to_string() } else if !l.carrier { "no cable".to_string() } else { ip_of(&l.name).map_or("connected, waiting for an address".to_string(), |a| format!("connected · {a}")) };
        let speed = l.speed.map(|v| format!(" · {v} Mb/s")).unwrap_or_default();
        let (t, c) = onoff(l.up);
        rows.push(DevRow::new(format!("Ethernet · {}", l.name), format!("{state}{speed} · {}", l.mac), Target::Ethernet(l.name.clone())).chip(t, c));
    }
    if eth.is_empty() {
        rows.push(DevRow::new("Ethernet", "no adapter detected", Target::Nothing).chip("not found", DIM));
    }
    let wlan_ids: Vec<String> = s.radios.iter().filter(|k| k.kind == "wlan").map(|k| k.id.clone()).collect();
    let wlan_on = radio_on(&s.radios.iter().filter(|k| k.kind == "wlan").cloned().collect::<Vec<_>>());
    let hard = s.radios.iter().any(|k| k.kind == "wlan" && k.hard);
    let wifi: Vec<_> = s.links.iter().filter(|l| l.kind == NetKind::Wifi).collect();
    for l in &wifi {
        let on = l.up && wlan_on;
        let state = if hard { "switched off by a key or switch on the machine".to_string() } else if !on { "off".to_string() } else if !l.carrier { "on, not connected to a network".to_string() } else { ip_of(&l.name).map_or("connected, waiting for an address".to_string(), |a| format!("connected · {a}")) };
        let (t, c) = onoff(on);
        let mut row = DevRow::new(format!("WiFi · {}", l.name), format!("{state} · {}", l.mac), if hard { Target::Nothing } else { Target::Wifi(l.name.clone(), wlan_ids.clone()) }).chip(t, c);
        if hard {
            row = row.chip("hardware off", WARN);
        }
        rows.push(row);
    }
    if wifi.is_empty() {
        let sub = if let Some(t) = &s.bcm_nodriver { t.as_str() } else if s.radios.iter().any(|k| k.kind == "wlan") { "a radio is present but has no driver loaded (it may need firmware)" } else { "no adapter detected, so WiFi stays disabled" };
        rows.push(DevRow::new("WiFi", sub, Target::Nothing).chip(if s.bcm_nodriver.is_some() { "no driver" } else { "not found" }, DIM));
    }
    // the private MAC address of each adapter, after the adapters themselves
    rows.extend(s.mac.iter().map(|i| mac_row(i, host)));
    rows
}

/// What the "Screen in use" row says: the size the shell is driving now, not the framebuffer size sysfs reported at the last refresh
/// (which stayed at 1920x1080 on a Mac mini while the shell drew 3840x2160). `kms` are the displays the shell drives itself (name and
/// size); `driven` the size of the framebuffer it draws on; `fb` the framebuffer's own line ("3840x2160 · 32 bit · i915drmfb").
pub fn screen_in_use(fb: Option<&str>, driven: Option<(u32, u32)>, kms: &[(String, (u32, u32))]) -> String {
    if !kms.is_empty() {
        return format!("{} (the shell draws on each display itself)", kms.iter().map(|(n, (w, h))| format!("{n} {w}x{h}")).collect::<Vec<_>>().join(", "));
    }
    match (driven, fb) {
        (Some((w, h)), Some(fb)) if fb.starts_with(&format!("{w}x{h} ")) || fb == format!("{w}x{h}") => fb.to_string(),
        (Some((w, h)), Some(fb)) => format!("{w}x{h} drawn by the shell · framebuffer {fb}"),
        (Some((w, h)), None) => format!("{w}x{h} drawn by the shell"),
        (None, Some(fb)) => fb.to_string(),
        (None, None) => "no framebuffer found".into(),
    }
}

pub(crate) fn display_rows(s: &Facts, in_use: &str) -> Vec<DevRow> {
    if s.display_unserved {
        return unserved_row("Display", "this page cannot read the displays and the backlights");
    }
    let mut rows = Vec::new();
    let scr = &s.screen;
    rows.push(DevRow::new("Screen in use", in_use, Target::Nothing));
    let mut idle = 0;
    for o in &scr.outputs {
        if !o.connected {
            idle += 1;
            continue;
        }
        let mut modes: Vec<&String> = Vec::new();
        for m in &o.modes {
            if !modes.contains(&m) {
                modes.push(m); // the same size can be listed once per refresh rate
            }
        }
        let sub = match modes.split_first() {
            None => "connected".to_string(),
            Some((best, rest)) if rest.is_empty() => format!("best {best}"),
            Some((best, rest)) => format!("best {best} · also {}", rest.iter().take(4).map(|m| m.as_str()).collect::<Vec<_>>().join(", ")),
        };
        rows.push(DevRow::new(format!("Output · {}", o.name), sub, Target::Nothing).chip("connected", OK));
    }
    if scr.outputs.iter().any(|o| o.connected) {
        rows.push(DevRow::new("Look again", "Press Enter: the computer reads the connected displays again and uses the best size they offer (use it when a display shows a smaller size than it can do). It also happens by itself when a display is plugged in.", Target::LookAgain));
    }
    if idle > 0 {
        rows.push(DevRow::new("Other outputs", format!("{idle} not connected"), Target::Nothing).chip("free", DIM));
    }
    for b in &scr.backlights {
        rows.push(DevRow::new(format!("Brightness · {}", b.name), "How bright this screen's backlight is. It never goes fully dark.", Target::Backlight(b.name.clone())).with_slider(SliderVal { value: b.percent as i64, min: 5, max: 100, step: 5, unit: "%" }));
    }
    rows
}

/// What the Sound page reads live (not part of the two-second picture): the Bluetooth sound line and the browser sound status.
pub(crate) struct Live {
    pub bt: BtSound,
    pub web_status: String,
    pub mixer: Option<MixerFacts>,
}

pub(crate) fn sound_rows(s: &Facts, prefs: &iyakki_shared::audioout::SoundSettings, advanced: bool, mic_choice: &str, live: &Live) -> Vec<DevRow> {
    use iyakki_shared::audioout::choose;
    use iyakki_shared::audioout::Kind;
    if s.sound_unserved {
        return unserved_row("Sound", "this page cannot read the sound cards and the outputs");
    }
    let (outputs, soft_card) = (&s.sound.outputs, s.sound.soft_card);
    if s.cards.is_empty() && outputs.is_empty() {
        if let Some(line) = &s.sound.starting {
            return vec![DevRow::new("Sound", line.clone(), Target::Nothing).chip("starting", WARN)];
        }
        return vec![DevRow::new("Sound", format!("no sound card detected · {}", iyakki_shared::audioout::NO_OUTPUT), Target::Nothing).chip("not found", DIM)];
    }
    let mut rows = Vec::new();
    // which output IYAKKI plays on, and why
    let choice = choose(outputs, &prefs.output);
    let mode = if choice.chosen {
        "chosen"
    } else if !prefs.output.is_empty() {
        "Automatic (chosen one missing)"
    } else {
        "Automatic"
    };
    let (sub, chip) = match &choice.output {
        Some(o) => (format!("playing on {} · {}", o.label(), choice.reason), (if choice.chosen { "CHOSEN" } else { "AUTO" }, OK)),
        None => (choice.reason.clone(), ("NO OUTPUT", WARN)),
    };
    rows.push(DevRow::new(format!("Sound output · {mode}"), sub, Target::SoundChoice).chip(chip.0, chip.1));
    // IYAKKI's own volume: a software volume on the output (ALSA softvol) when it has no hardware volume, else applied to
    // the sound IYAKKI plays
    let hdmi = choice.output.as_ref().is_some_and(|o| o.kind == Kind::Hdmi);
    let help = if soft_card.is_some() {
        "This output has no hardware volume: IYAKKI gives it a software volume (ALSA softvol) that every program follows, media players included."
    } else if hdmi {
        "Volume is applied by IYAKKI for HDMI (HDMI has no hardware volume): radio, media, reading aloud and sounds."
    } else {
        "Applied by IYAKKI to the radio, media, reading aloud and sounds."
    };
    let mut vol = DevRow::new("IYAKKI volume", help, Target::SoftVolume).with_slider(SliderVal { value: prefs.volume_pct as i64, min: 0, max: 100, step: 5, unit: "%" });
    vol = if prefs.muted { vol.chip("muted", WARN) } else { vol.chip(format!("{}%", prefs.volume_pct), OK) };
    rows.push(vol);
    for o in outputs {
        let active = choice.output.as_ref().is_some_and(|a| a.key() == o.key());
        let mut row = DevRow::new(o.label(), format!("card {} · device {} · {} · {}", o.card, o.device, o.alsa(), o.state()), Target::SoundOut(o.key(), o.alsa()));
        if active {
            row = row.chip("IN USE", OK);
        } else if o.connected == Some(true) {
            row = row.chip("connected", OK);
        } else if o.connected == Some(false) {
            row = row.chip(if o.kind == Kind::Hdmi { "no monitor" } else { "unplugged" }, DIM);
        }
        rows.push(row);
    }
    if let Some(line) = &s.sound.starting {
        rows.push(DevRow::new("Built-in speakers", line.clone(), Target::Nothing).chip("starting", WARN));
    }
    if let Some(line) = &s.sound.busy {
        rows.push(DevRow::new("Sound card in use", line.clone(), Target::Nothing).chip("busy", WARN));
    }
    if let Some(line) = &s.cs8409 {
        rows.push(DevRow::new("Built-in speakers", line.clone(), Target::Nothing).chip("no driver", WARN));
    }
    for c in &s.cards {
        rows.push(card_row(c, soft_card.or(s.sound.hw_ignored), s.sound.hw_ignored, prefs));
    }
    rows.extend(mixer_rows(prefs, live));
    rows.extend(mic_rows(&s.mics, mic_choice, s.mic_t2));
    advanced_sound_rows(s, prefs, &choice, advanced, &mut rows);
    rows
}

/// The Microphone part of the Sound page: which input is used and why, every input with the one in use marked, the Test row, and (when none was
/// found) what to plug in. The same choice (`VoiceSettings::mic`) serves dictation and the web pages in the Browser.
pub fn mic_rows(mics: &[Mic], chosen: &str, t2: T2Mic) -> Vec<DevRow> {
    let t2_hidden = t2 == T2Mic::Off;
    let picked = iyakki_shared::voicedesk::pick_mic(mics, chosen);
    let mut rows = Vec::new();
    let (sub, chip): (String, (&str, _)) = match picked {
        Some(m) if !chosen.is_empty() && m.id == chosen => (format!("recording from {} ({})", m.label, m.id), ("CHOSEN", OK)),
        Some(m) if !chosen.is_empty() => (format!("the chosen microphone is missing: recording from {} ({}) instead", m.label, m.id), ("AUTO", WARN)),
        Some(m) => (format!("Automatic: recording from {} ({})", m.label, m.id), ("AUTO", OK)),
        None => (
            if t2_hidden { "no microphone found: the Mac's built-in microphones are hidden on purpose (they listen all the time). Plug in a USB microphone or a camera with one." } else { "no microphone found: plug in a USB microphone or a camera that has one." }.to_string(),
            ("NO MIC", WARN),
        ),
    };
    rows.push(DevRow::new("Microphone", sub, Target::SoundMic(String::new())).chip(chip.0, chip.1));
    for m in mics {
        let used = picked.is_some_and(|p| p.id == m.id);
        let mut r = DevRow::new(m.label.clone(), format!("{}{}", m.id, if m.usb { " · USB" } else { "" }), Target::SoundMic(m.id.clone()));
        if used {
            r = r.chip("IN USE", OK);
        }
        rows.push(r);
    }
    if t2 != T2Mic::Absent {
        let on = t2 == T2Mic::On;
        rows.push(
            DevRow::new(
                T2_MIC_TITLE,
                if on { "The Mac's own microphone is allowed until the next restart. Press Enter to forbid it again. If the Mac freezes while you record, restart it: it comes back with this off." } else { T2_MIC_HELP },
                Target::SoundT2Mic,
            )
            .chip(if on { "on" } else { "off" }, if on { WARN } else { DIM }),
        );
    }
    if picked.is_some() {
        rows.push(DevRow::new("Test microphone", "Press Enter or r, then speak for three seconds: it says how loud it was. A very low number means the microphone is muted or too quiet.", Target::SoundMicTest));
    }
    rows
}

pub const T2_MIC_TITLE: &str = "Use the Mac's built-in microphone (experimental)";
pub const T2_MIC_HELP: &str = "Off: the T2 chip's sound driver can freeze the whole Mac when it records, so the built-in microphones are hidden. Press Enter to allow them until the next restart (it asks first). A USB microphone or a camera with one needs none of this.";

/// What the Sound page says about the experimental mixer: its switch with the explanation and, when it is on, a live status line.
pub const MIXER_TITLE: &str = "Mix sounds from several apps (experimental)";
pub const MIXER_HELP: &str = "Radio, voice, alarms and notifications can play together and the others get quieter while one speaks. The web browser's own sound is not mixed unless you also turn on the row below; without it, the browser asks before it takes the sound card from a player.";

pub const WEB_MIX_TITLE: &str = "Browser sound through the mixer (experimental)";
pub const WEB_MIX_HELP: &str = "The web browser's sound is sent into the mixer through a pipe instead of opening the sound card itself, so it can play with the radio and be turned down for speech. Needs the mixer above. Applies the next time the web engine starts. Not tested on real hardware yet: if the browser goes silent, turn it off.";

pub const BT_SOUND_TITLE: &str = "Bluetooth headphones and speakers";

/// The row that sends the sound of the whole computer to paired Bluetooth headphones or a speaker (F-NET-28): Enter or B starts it (after a
/// card) or stops it. The pairing itself is in Settings -> Bluetooth.
fn bluetooth_row(v: &BtSound) -> DevRow {
    let help = if v.sinks.is_empty() {
        "No headphones or speaker are paired: put them in pairing mode and pair them in Settings -> Bluetooth first. Then this row sends all of this computer's sound to them (SBC only) and silences its own speakers until you stop it.".to_string()
    } else {
        format!("{} Paired: {}. Press Enter or B to {}; the computer's own speakers are silent while it sends.", v.line, v.sinks.iter().map(|s| s.1.clone()).collect::<Vec<_>>().join(", "), if v.active { "stop sending" } else { "send all sound to them" })
    };
    DevRow::new(BT_SOUND_TITLE, help, Target::SoundBluetooth).chip(if v.active { "sending" } else { "off" }, if v.active { OK } else { DIM })
}

fn mixer_rows(prefs: &iyakki_shared::audioout::SoundSettings, live: &Live) -> Vec<DevRow> {
    let mut rows = vec![DevRow::new(MIXER_TITLE, MIXER_HELP, Target::SoundMixer).chip(if prefs.mixer { "on" } else { "off" }, if prefs.mixer { WARN } else { DIM })];
    rows.push(DevRow::new(WEB_MIX_TITLE, WEB_MIX_HELP, Target::SoundWebMix).chip(if prefs.web_mix { "on" } else { "off" }, if prefs.web_mix { WARN } else { DIM }));
    rows.push(bluetooth_row(&live.bt));
    rows.push(DevRow::new("Browser sound status", live.web_status.clone(), Target::Nothing).chip(if prefs.web_mix && prefs.mixer { "on" } else { "off" }, DIM));
    if prefs.mixer {
        let (state, line) = match &live.mixer {
            Some(st) => (if st.sink_open { "running" } else { "idle" }, format!("{} · {}{}", if st.sink_open { "running" } else { "idle" }, st.detail, st.last_error.as_ref().map(|e| format!(" · last problem: {e}")).unwrap_or_default())),
            None => ("idle", "idle · 0 source(s) · 0.0% of a core · 0 underrun(s)".to_string()),
        };
        rows.push(DevRow::new("Mixer status", line, Target::Nothing).chip(state, if state == "running" { OK } else { DIM }));
    }
    rows
}

/// The Advanced part of the Sound page: boost, which volume control, the hardware self-check and the speaker tests.
fn advanced_sound_rows(s: &Facts, prefs: &iyakki_shared::audioout::SoundSettings, choice: &iyakki_shared::audioout::Choice, advanced: bool, rows: &mut Vec<DevRow>) {
    use iyakki_shared::audioout::VolumeMode;
    rows.push(DevRow::new("Advanced", if advanced { "Boost, which volume control, speaker tests. Press A or Enter to hide." } else { "Boost, which volume control, speaker tests. Press A or Enter to show." }, Target::SoundAdvanced).chip(if advanced { "shown" } else { "hidden" }, DIM));
    if advanced {
        let ms = prefs.highlight_offset_ms;
        let chip = if ms == 0 { "0 ms".to_string() } else { format!("{ms:+} ms") };
        rows.push(
            DevRow::new("Highlight timing offset", format!("Moves the lit word of TALES and chat read-aloud against the sound: later (+) if the word runs ahead of the voice, earlier (-) if it lags behind. -500 to 500 ms, 0 is the mixer's own measure. Now {chip}. + and - step 25 ms, Enter sets 0."), Target::SoundHighlightOffset)
                .with_slider(SliderVal { value: ms as i64, min: -500, max: 500, step: 25, unit: " ms" })
                .chip(chip, if ms == 0 { DIM } else { WARN }),
        );
    }
    let (true, Some(o)) = (advanced, choice.output.as_ref()) else { return };
    // the boost is part of IYAKKI's own volume path: it is offered whenever that path is (or would be) in use, and otherwise shown with the way to turn it on
    let hw_now = o.uses_hw_volume(prefs.volume_mode_for(&o.card_id));
    if s.sound.soft_card.is_some() || !hw_now || o.hw_volume.is_some() {
        let db = prefs.boost_for(&o.card_id);
        let mut r = DevRow::new(format!("Boost · {}", o.card_name), "Extra software gain for a card whose speakers are too quiet at 100 %. May distort: loud peaks are clipped. Take effect with the next sound. 0 dB is off.", Target::SoundBoost(o.card_id.clone())).with_slider(SliderVal { value: db as i64, min: 0, max: iyakki_shared::softvol::MAX_BOOST_DB as i64, step: 1, unit: " dB" });
        r = if hw_now && s.sound.soft_card.is_none() { r.chip("needs Software volume control", DIM) } else if db > 0 { r.chip(format!("+{db} dB"), WARN) } else { r.chip("off", DIM) };
        rows.push(r);
    }
    if let Some(ctl) = &o.hw_volume {
        let mode = prefs.volume_mode_for(&o.card_id);
        let using = if o.uses_hw_volume(mode) { "the card's hardware control" } else { "IYAKKI's software volume" };
        let dummy = if o.dummy_volume {
            " This codec is known to have a hardware control that does nothing."
        } else if o.hw_unproven() {
            " This codec has several output controls (speaker, headphone), so IYAKKI's own volume is used until you confirm the card's."
        } else {
            ""
        };
        rows.push(DevRow::new(format!("Volume control · {}", mode.label()), format!("Now using {using}. Enter switches Automatic, Hardware, Software.{dummy}"), Target::SoundVolMode(o.card_id.clone())).chip(mode.label(), if mode == VolumeMode::Automatic { DIM } else { WARN }));
        rows.push(DevRow::new("Does the hardware volume work?", format!("Plays a quiet tone at 100 % and again at about 12 % of the card's {ctl} control; you say whether the second was quieter. Enter starts."), Target::SoundHwCheck(o.card, o.device, ctl.clone(), o.card_id.clone())));
    }
    rows.push(DevRow::new("Stereo test", "The left speaker for 1 s, then the right one, through the same path and volume as the radio.", Target::SoundPattern(false)));
    if s.sound.mix_channels.is_some_and(|n| n > 2) {
        rows.push(DevRow::new("Channel walk", "Every channel of this four-channel card alone for 1 s, to tell which speaker is which.", Target::SoundPattern(true)));
    }
}

/// One card's mixer row. The card that carries IYAKKI's software volume (its only control is IYAKKI's softvol) moves the
/// IYAKKI volume, so the two never disagree and mute keeps the level to come back to.
pub fn card_row(c: &CardFacts, soft_card: Option<u32>, ignored: Option<u32>, prefs: &iyakki_shared::audioout::SoundSettings) -> DevRow {
    let v = c.volume.as_ref();
    let title = if c.long_name.is_empty() { c.name.clone() } else { c.long_name.clone() };
    let soft = soft_card == Some(c.index) && (ignored == Some(c.index) || v.is_none_or(|v| v.control == iyakki_shared::softvol::CONTROL));
    if soft {
        let row = DevRow::new(format!("Sound · {title}"), "no hardware volume · IYAKKI's software volume (the IYAKKI volume above)", Target::SoftVolume).with_slider(SliderVal { value: prefs.volume_pct as i64, min: 0, max: 100, step: 5, unit: "%" });
        return if prefs.muted { row.chip("muted", WARN) } else { row.chip(format!("{}%", prefs.volume_pct), OK) };
    }
    let (sub, chip) = match v {
        Some(v) if v.muted => (format!("{} · muted", v.control), ("muted".to_string(), WARN)),
        Some(v) => (format!("{} volume", v.control), (format!("{}%", v.percent), OK)),
        None => ("no volume control on this card".to_string(), ("no mixer".to_string(), DIM)),
    };
    let target = if v.is_some() { Target::Card(c.index) } else { Target::Nothing };
    let mut row = DevRow::new(format!("Sound · {title}"), sub, target).chip(chip.0, chip.1);
    if let Some(v) = v {
        row = row.with_slider(SliderVal { value: v.percent as i64, min: 0, max: 100, step: 5, unit: "%" });
    }
    row
}

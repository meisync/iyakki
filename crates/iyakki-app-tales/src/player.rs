//! F-SDK-9970: the rest of the older tile's player bar and the reading of a story while it is still being written. The voice and speed chips (the port names the
//! voices, remembers the choice and says whether a voice has a speed control), the level bars that follow the sound, the keys `o` (next voice), `+` and `-` (speed) and
//! the two chat tools; and the reader that goes on paragraph by paragraph behind the writing model when "Read a story aloud when it is written" is on. Nothing
//! here opens a sound output or a speech engine: it is all the port's, as in the rest of the app.

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::tales::{pieces, SPEED_MAX, SPEED_MIN};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::{Radius, Space};

use super::*;

/// A tap on the speed chip, or a `+` or `-`, moves the speed by this much (the chip wraps round from the fastest to the slowest).
const CHIP_STEP: f32 = 0.1;
/// How tall each level bar stands at the loudest, as a share of the bars' room (the bars are the same for every sound; the level scales them).
const BAR_SHAPE: [f32; 7] = [0.55, 0.9, 0.7, 1.0, 0.65, 0.85, 0.5];
const PERCENT: f32 = 100.0;

/// "1.1x", "1.0x", "0.85x": the speed as the chip says it.
pub(crate) fn speed_label(s: f32) -> String {
    let t = format!("{s:.2}");
    let t = t.trim_end_matches('0');
    let t = if t.ends_with('.') { format!("{t}0") } else { t.to_string() };
    format!("{t}x")
}

fn round2(x: f32) -> f32 {
    (x * PERCENT).round() / PERCENT
}

impl TalesApp {
    /// Ask the port which voices it offers and which one and what speed are in use.
    pub(crate) fn load_voices(&mut self) {
        self.voices = self.port.read_voices();
        self.voice = self.port.read_voice();
        self.speed = self.port.read_speed();
    }

    fn voice_label(&self) -> String {
        self.voices.iter().find(|v| v.id == self.voice).map(|v| v.label.clone()).unwrap_or_else(|| self.voice.clone())
    }

    pub(crate) fn takes_speed(&self) -> bool {
        self.voices.iter().any(|v| v.id == self.voice && v.takes_speed)
    }

    /// The chips of the player bar: (label, action, key). None while nothing is read or the port offers no voice.
    pub(crate) fn chips(&self) -> Vec<(String, u32, &'static str)> {
        if !self.state.active() || self.voices.is_empty() {
            return Vec::new();
        }
        let mut v = vec![(format!("Voice: {}", self.voice_label()), A_VOICE, "o")];
        if self.takes_speed() {
            v.push((format!("Speed: {}", speed_label(self.speed)), A_SPEED, "+ -"));
        }
        v
    }

    /// What a change of voice or speed does to a reading that is going on: it goes on from the sentence it is at, with the new voice.
    fn restart_here(&mut self) {
        if self.state.active() && self.job.is_some() {
            drop(self.seek_sentence(Some(0)));
        }
    }

    /// Faster (`up`) or slower by one step; from the fastest, the next step is the slowest (the chip).
    pub(crate) fn step_speed(&mut self, up: bool) {
        if !self.takes_speed() {
            return;
        }
        let next = if up {
            if self.speed + CHIP_STEP > SPEED_MAX + 0.001 {
                SPEED_MIN
            } else {
                self.speed + CHIP_STEP
            }
        } else {
            (self.speed - CHIP_STEP).max(SPEED_MIN)
        };
        match self.set_speed(round2(next)) {
            Ok(()) => self.restart_here(),
            Err(e) => self.say(e, false),
        }
    }

    fn set_speed(&mut self, speed: f32) -> Result<(), String> {
        self.port.set_read_speed(speed)?;
        self.speed = speed;
        Ok(())
    }

    fn set_voice(&mut self, id: &str) -> Result<(), String> {
        self.port.set_read_voice(id)?;
        self.voice = id.to_string();
        Ok(())
    }

    /// The next voice of the list (the chip).
    pub(crate) fn next_voice(&mut self) {
        let Some(at) = self.voices.iter().position(|v| v.id == self.voice) else { return };
        let id = self.voices[(at + 1) % self.voices.len()].id.clone();
        match self.set_voice(&id) {
            Ok(()) => self.restart_here(),
            Err(e) => self.say(e, false),
        }
    }

    /// The level bars: they stand as high as the sound is loud while it plays (not while it is paused or waits for a piece).
    pub(crate) fn draw_level(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, view_w: f32) -> f32 {
        // lane talesui: the room of the bars is ALWAYS there while a reading is on (a flat line of small bars when nothing is heard: a pause, a gap between
        // sentences, a port that cannot tell the level), so the story below never moves up and down as the bars come and go
        let sounding = self.state.status == Reading::Playing && self.level > 0.0;
        let level = if sounding { self.level.clamp(0.0, 1.0) } else { 0.0 };
        let room = m.control_h();
        let bar_w = m.gap(Space::Sm);
        let gap = m.gap(Space::Xs);
        let n = BAR_SHAPE.len();
        let total = n as f32 * bar_w + (n - 1) as f32 * gap;
        let x0 = (view_w - total).max(0.0);
        let x0 = x0 / 2.0;
        for (i, shape) in BAR_SHAPE.iter().enumerate() {
            let h = (room * shape * level).max(bar_w);
            c.rrect(Rect::new(x0 + i as f32 * (bar_w + gap), y + room - h, bar_w, h), bar_w / 2.0, if sounding { th.accent } else { th.dim });
        }
        if !sounding {
            return y + room + m.gap(Space::Md);
        }
        c.hit(Rect::new(x0, y, total, room), Hit::new(A_LEVEL, format!("Sound level: {}%", (level * PERCENT).round()), Role::Text));
        y + room + m.gap(Space::Md)
    }

    // ---- the sentence lit inside the text (F-SDK-3111)

    /// The part of a block (its characters) that the sentence being read covers: `base` is where the block starts in the text that is read. White space at both ends is left out.
    fn lit_in(&self, base: usize, text: &str) -> Option<(usize, usize)> {
        self.job.as_ref()?;
        self.part_in(self.state.range, base, text)
    }

    /// The part of a block that the word being said covers (the same characters as the sentence's), when the engine gives timing and the word lies in this block.
    fn word_in(&self, base: usize, text: &str) -> Option<(usize, usize)> {
        self.job.as_ref()?;
        self.part_in(self.state.word?, base, text)
    }

    fn part_in(&self, range: (usize, usize), base: usize, text: &str) -> Option<(usize, usize)> {
        let chars: Vec<char> = text.chars().collect();
        let (a, b) = range;
        let (mut a, mut b) = (a.max(base), b.min(base + chars.len()));
        if a >= b {
            return None;
        }
        a -= base;
        b -= base;
        while a < b && chars[a].is_whitespace() {
            a += 1;
        }
        while b > a && chars[b - 1].is_whitespace() {
            b -= 1;
        }
        (a < b).then_some((a, b))
    }

    /// A paragraph of the story: its lines, with the sentence being read lit behind its words (the accent, light) on every line it touches.
    pub(crate) fn para_lit(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, role: TypeRole, style: TextStyle, text: &str, base: usize) -> f32 {
        let size = m.size(role);
        let lead = m.leading(size);
        let chars: Vec<char> = text.chars().collect();
        let lit = self.lit_in(base, text);
        let word = self.word_in(base, text).filter(|w| lit.is_some_and(|l| w.0 >= l.0 && w.1 <= l.1));
        let word_tint = [th.accent[0], th.accent[1], th.accent[2], WORD_ALPHA];
        let tint = [th.accent[0], th.accent[1], th.accent[2], LIT_ALPHA];
        let pad = m.gap(Space::Xs);
        let mut y = y;
        let mut at = 0;
        for line in wrap(c, size, style, text, w) {
            // where this line sits in the block (the lines were cut at white space)
            while at < chars.len() && chars[at].is_whitespace() {
                at += 1;
            }
            let (s, mut e) = (at, at);
            for ch in line.chars() {
                if ch == ' ' {
                    while e < chars.len() && chars[e].is_whitespace() {
                        e += 1;
                    }
                } else {
                    e += 1;
                }
            }
            at = e.min(chars.len());
            if let Some((a, b)) = lit.filter(|(a, b)| *a < at && *b > s) {
                let line_chars: Vec<char> = line.chars().collect();
                let from = (a.max(s) - s).min(line_chars.len());
                let to = (b.min(at) - s).min(line_chars.len());
                let before: String = line_chars[..from].iter().collect();
                let upto: String = line_chars[..to].iter().collect();
                let x0 = if from == 0 { 0.0 } else { c.measure(size, &before, style) };
                let x1 = c.measure(size, &upto, style);
                let left = (x0 - pad).max(0.0);
                let right = (x1 + pad).min(w);
                c.rrect(Rect::new(left, y, (right - left).max(pad), lead), m.radius(Radius::Sm), tint);
                // the word being said, on this line when it is on it: the stronger light, from the word's own first letter to its last
                if let Some((wa, wb)) = word.filter(|(wa, wb)| *wa < at && *wb > s) {
                    let wf = (wa.max(s) - s).min(line_chars.len());
                    let wt = (wb.min(at) - s).min(line_chars.len());
                    let wx0 = if wf == 0 { 0.0 } else { c.measure(size, &line_chars[..wf].iter().collect::<String>(), style) };
                    let wx1 = c.measure(size, &line_chars[..wt].iter().collect::<String>(), style);
                    let wl = (wx0 - pad / 2.0).max(0.0);
                    let wr = (wx1 + pad / 2.0).min(w);
                    c.rrect(Rect::new(wl, y, (wr - wl).max(pad), lead), m.radius(Radius::Sm), word_tint);
                }
                let top = self.lit_at.get().map_or(y, |(t, _)| t);
                self.lit_at.set(Some((top, y + lead - top)));
            }
            c.text(0.0, y, size, th.text, &line, style);
            y += lead;
        }
        y
    }

    /// While a story is read the page follows the sentence: when the sentence changes, scroll the least that shows it (the frame after, as the area is laid out by the frame).
    pub(crate) fn follow_lit(&mut self) {
        if self.job.is_none() {
            self.lit_followed = None;
            return;
        }
        if let Some((top, h)) = self.lit_at.get() {
            if self.lit_followed != Some(self.state.chunk) {
                self.scroll.ensure_visible(top, h);
                self.lit_followed = Some(self.state.chunk);
            }
        }
    }

    // ---- reading while the story is written

    /// Called on every beat while the model writes: when the preference says so, the paragraphs that are finished are read, and the reader goes on from where it was when it
    /// has said them all and the next one has come. A voice that needs a yes (the text would go to another machine) is not started here; the person presses Read.
    pub(crate) fn stream_reading(&mut self) {
        let Some(text) = self.story_text().filter(|t| !t.trim().is_empty()) else { return };
        if !self.prefs.read_when_written || self.revising.is_some() || self.job.is_some() {
            return;
        }
        let done = self.streamed.unwrap_or(0);
        if self.streamed.is_some() && pieces(&text).len() <= done {
            return;
        }
        if !self.port.allowed() || self.port.sound_output().is_err() || self.port.consent().is_some() {
            return;
        }
        if self.port.read_start(&text, done).is_ok() {
            self.job = Some(text);
            self.streamed = Some(done);
            self.state = self.port.read_state();
        }
    }

    /// What the reader did when a reading ends: while a story is read as it is written, the end of one piece is not the end of the story.
    pub(crate) fn stream_piece_done(&mut self, text: &str) -> bool {
        if self.streamed.is_none() {
            return false;
        }
        let said = pieces(text).len();
        let all = self.story_text().map(|t| pieces(&t).len()).unwrap_or(0);
        self.streamed = Some(said);
        if self.is_writing() || all > said {
            return true;
        }
        self.streamed = None;
        false
    }

    // ---- chat tools

    pub(crate) fn run_tool_player(&mut self, tool: &str, args: &Args) -> Result<String, String> {
        match tool {
            "tales_read_voices" => {
                if self.voices.is_empty() {
                    return Ok(iyakki_ui_sdk::tales::NO_VOICES.into());
                }
                Ok(self
                    .voices
                    .iter()
                    .map(|v| {
                        let speed = if v.takes_speed { format!(", speed {}", speed_label(self.speed)) } else { String::new() };
                        format!("{}: {} ({}{}){}", v.id, v.label, v.source, speed, if v.id == self.voice { " [in use]" } else { "" })
                    })
                    .collect::<Vec<_>>()
                    .join("; "))
            }
            "tales_read_voice_set" => {
                if self.voices.is_empty() {
                    return Err(iyakki_ui_sdk::tales::NO_VOICES.into());
                }
                let id = args.str("voice").map(str::to_string);
                let speed = args.num("speed").map(|s| s as f32);
                if id.is_none() && speed.is_none() {
                    return Err("say the voice (id from tales_read_voices), the speed, or both".into());
                }
                let target = id.clone().unwrap_or_else(|| self.voice.clone());
                let Some(choice) = self.voices.iter().find(|v| v.id == target).cloned() else {
                    return Err(format!("There is no reading voice called \"{target}\"; the voices are listed by tales_read_voices."));
                };
                if let Some(s) = speed {
                    if !choice.takes_speed {
                        return Err(format!("The voice \"{}\" has no speed control.", choice.label));
                    }
                    if !(SPEED_MIN..=SPEED_MAX).contains(&s) {
                        return Err(format!("The speed is between {SPEED_MIN} and {SPEED_MAX}."));
                    }
                }
                let mut said = Vec::new();
                if let Some(id) = id {
                    self.set_voice(&id)?;
                    said.push(format!("Voice: {}.", choice.label));
                }
                if let Some(s) = speed {
                    self.set_speed(round2(s))?;
                    said.push(format!("Speed: {}.", speed_label(round2(s))));
                }
                self.restart_here();
                Ok(said.join(" "))
            }
            _ => Err(format!("Unknown tool {tool}")),
        }
    }
}


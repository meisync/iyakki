//! The management side of CAMERAS (F-SDK-945): the saved cameras with add, edit and remove (the password in a masked field, never shown again), who may watch (a Yes or No per
//! person), the certificate of an encrypted camera that waits for the person's yes, listening to a camera's sound, the recordings page (mode, weekly windows, limits, the days, a
//! playback with earlier and later, an export that asks first, the log of who looked) and the motion page (mode, sensitivity, alerts, quiet hours, the zones and masks, the events).
//! Everything goes through a [`CamerasAdminPort`]: the app opens no stream, no vault, no file; the port knows the person, refuses in words and writes the audit lines.
//!
//! Lists are [`ListView`]s (wheel, trackpad, a finger and keys scroll them), the questions are Material [`Dialog`]s, the forms are [`ModalForm`]s. Every colour is the Look's and every
//! size the skin's. Not here: drawing a new zone or mask on the picture (the shapes are listed and removed; the older tile's pointer drawing is not ported).

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::camadmin::{CamInfo, CamerasAdminPort, Kind, Listen, MotionChange, MotionMode, NewCam, PlayFrame, RecChange, RecMode, RecSeek};
use iyakki_ui_sdk::canvas::{fit, contain, Canvas, Image, ImageFormat, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::dragshape::{DragEvent, DragShape};
use iyakki_ui_sdk::polyshape::{PolyEvent, PolyShape};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::toolbar::button_flow_more;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::ButtonSpec;

// ---- action numbers (the camera view owns 600 to 699)
pub const A_MANAGE: u32 = 700;
const A_ADD: u32 = 710;
const A_EDIT: u32 = 711;
const A_REMOVE: u32 = 712;
const A_TRUST: u32 = 713;
const A_LISTEN: u32 = 714;
const A_REC: u32 = 715;
const A_MOTION: u32 = 716;
const A_BACK: u32 = 717;
const A_MODE: u32 = 718;
pub(crate) const A_WINDOWS: u32 = 719;
const A_OPEN_DAY: u32 = 720;
pub(crate) const A_LOG: u32 = 721;
pub(crate) const A_LIMITS: u32 = 722;
const A_EARLIER: u32 = 723;
const A_LATER: u32 = 724;
const A_EXPORT: u32 = 725;
const A_SENS_DOWN: u32 = 726;
const A_SENS_UP: u32 = 727;
const A_ALERTS: u32 = 728;
const A_MASK_STORE: u32 = 729;
const A_QUIET: u32 = 730;
pub(crate) const A_EVENTS: u32 = 731;
const A_SHAPE_REMOVE: u32 = 732;
/// F-SDK-7906: the two buttons that start drawing a zone or a mask on the picture, and the picture's own region.
const A_DRAW_ZONE: u32 = 736;
const A_DRAW_MASK: u32 = 737;
const A_DRAW_PICTURE: u32 = 738;
/// F-SDK-9301: the two buttons that start drawing a free polygon (point by point).
const A_DRAW_FREE_ZONE: u32 = 739;
const A_DRAW_FREE_MASK: u32 = 740;
/// F-SDK-9301: move a corner of the zone or mask the cursor is on.
const A_MOVE_CORNER: u32 = 741;

/// F-SDK-9301: what the drawing mode holds: a dragged rectangle or a free polygon.
enum Drawer {
    Rect(DragShape),
    Free(PolyShape),
    /// A saved shape's corners being carried: (its name, the polygon in edit mode). A lift saves the new corners in place.
    Edit(String, PolyShape),
}
const A_DISMISS: u32 = 733;
const A_MORE: u32 = 735;
const A_MENU: u32 = 1150;
const A_ASK: u32 = 1100;
const A_FORM: u32 = 1200;
const A_LIST: u32 = 4000;

/// A beat of the clock that rereads the list of cameras, in milliseconds.
const REFRESH_MS: u64 = 1000;
/// The most days a recording may be kept.
const MAX_KEEP_DAYS: f64 = 3650.0;
/// A beat that asks the port about the sound again while the person listens.
const LISTEN_MS: u64 = 250;
/// The most motion events the events page lists (a line says so when the list is full).
const EVENT_ROWS: usize = 200;
/// The buttons of a page take at most this part of the pane's height; the ones that do not fit are behind a last More button.
const BUTTONS_SHARE: f32 = 2.0;
/// The facts of a page take at most this part of the pane's height.
const FACTS_SHARE: f32 = 3.0;
/// A day, in milliseconds: the end of a day that has no recorded stretch yet.
const DAY_MS: u64 = 86_400_000;
/// The picture of a playback is at most this many label heights tall.
const PLAY_EM: f32 = 22.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Cameras,
    Recording(String),
    Playback(String),
    Log(String),
    Motion(String),
    Events(String),
}

#[derive(Clone, PartialEq)]
enum Edit {
    Camera(Option<String>),
    Windows(String),
    Limits,
    Quiet(String),
}

#[derive(Clone, PartialEq)]
enum Ask {
    Remove(String),
    Trust(String, String),
    Export(String, u64, u64),
    Shape(String, bool, String),
}

/// What the app does after an event of the management side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Stay,
    /// The person left the management side (back to the live view).
    Back,
}

pub struct Admin {
    port: Box<dyn CamerasAdminPort>,
    page: Page,
    list: ListView,
    cams: Vec<CamInfo>,
    people: Vec<String>,
    status: Option<(String, bool)>,
    form: Option<(Edit, ModalForm)>,
    ask: Option<(Ask, Dialog)>,
    /// The camera whose sound the person listens to, and what the port says about it.
    listening: Option<(String, Listen)>,
    last_ms: Option<u64>,
    listen_ms: Option<u64>,
    /// The playback: the frame shown and the start and the end of the day it came from.
    frame: Option<(PlayFrame, u64, u64)>,
    days: Vec<(u64, u64)>,
    /// The buttons the last frame left out for want of room (label, action), and the menu that offers them.
    more: Vec<(String, u32)>,
    menu: Option<Dialog>,
    /// The host clock of the last frame (see [`Admin::set_clock`]), for the form's and the dialogs' transition.
    now_ms: u64,
    /// F-SDK-7906: the drawing of a zone or a mask on the picture: (is it a mask, the widget). None when the page is not drawing.
    drawing: Option<(bool, Drawer)>,
    /// Where the picture was drawn last frame (the widget needs it to turn the pointer into shares); empty before the first frame.
    picture: std::cell::Cell<Rect>,
    /// The newest recorded picture of the camera, read once when the drawing starts (the backdrop to draw on); none when the camera has none.
    still: Option<PlayFrame>,
}

fn kind_words(c: &CamInfo) -> String {
    match c.kind {
        Kind::Usb => "this computer's own camera".to_string(),
        Kind::Network => c.address.clone(),
    }
}

impl Admin {
    pub fn new(port: Box<dyn CamerasAdminPort>) -> Admin {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        let mut a = Admin { port, page: Page::Cameras, list, cams: Vec::new(), people: Vec::new(), status: None, form: None, ask: None, listening: None, last_ms: None, listen_ms: None, frame: None, days: Vec::new(), more: Vec::new(), menu: None, now_ms: 0, drawing: None, picture: std::cell::Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)), still: None };
        a.reload();
        a
    }

    /// The host clock (`UiCx::now_ms`), set before `draw`: the dialogs drawn below have no `cx`.
    pub fn set_clock(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }

    // ---- what a test reads
    pub fn page(&self) -> &Page {
        &self.page
    }
    pub fn rows(&self) -> Vec<String> {
        self.list.shown()
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn in_form(&self) -> bool {
        self.form.is_some()
    }
    pub fn form_error(&self) -> Option<String> {
        self.form.as_ref().and_then(|(_, f)| f.error().map(String::from))
    }
    pub fn set_field(&mut self, i: usize, text: &str) {
        if let Some((_, f)) = self.form.as_mut() {
            f.set_value(i, text);
        }
    }
    pub fn set_choice(&mut self, i: usize, n: usize) {
        if let Some((_, f)) = self.form.as_mut() {
            f.set_choice(i, n);
        }
    }
    pub fn field(&self, i: usize) -> String {
        self.form.as_ref().map(|(_, f)| f.value(i)).unwrap_or_default()
    }
    pub fn submit_form(&mut self) {
        self.form_done(FormEvent::Submit);
    }
    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }
    pub fn ask_text(&self) -> String {
        self.ask.as_ref().map(|(_, d)| d.message.clone()).unwrap_or_default()
    }
    pub fn listening(&self) -> Option<(&str, &Listen)> {
        self.listening.as_ref().map(|(i, l)| (i.as_str(), l))
    }
    pub fn cameras(&self) -> &[CamInfo] {
        &self.cams
    }
    /// F-SDK-7906: `Some(is_mask)` while the person is drawing a shape on the picture.
    pub fn drawing(&self) -> Option<bool> {
        self.drawing.as_ref().map(|d| d.0)
    }
    /// The playback's frame time, when one is shown.
    pub fn playing(&self) -> Option<u64> {
        self.frame.as_ref().map(|f| f.0.ts_ms)
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.status = Some((t.into(), ok));
    }

    /// The camera the list has chosen.
    pub fn chosen(&self) -> Option<&CamInfo> {
        let id = self.list.cursor_id()?;
        self.cams.iter().find(|c| c.id == id)
    }

    /// Choose the camera with this id (what a tap on its row does).
    pub fn choose(&mut self, id: &str) -> bool {
        let rows = self.list.rows();
        match rows.iter().position(|&i| self.list.items()[i].id == id) {
            Some(pos) => {
                self.list.pick.cursor = pos;
                true
            }
            None => false,
        }
    }

    /// Read the list of cameras again (and the rows of the page).
    pub fn reload(&mut self) {
        self.cams = self.port.cameras();
        self.people = self.port.people();
        self.fill();
    }

    fn fill(&mut self) {
        let keep = self.list.cursor_id().map(str::to_string);
        let items: Vec<Item> = match self.page.clone() {
            Page::Cameras => self
                .cams
                .iter()
                .map(|c| {
                    let who = if c.kind == Kind::Usb { "everybody who may use the camera app".to_string() } else { format!("{}{}", c.owner, c.allowed.iter().map(|p| format!(", {p}")).collect::<String>()) };
                    let waiting = self.port.trust_waiting(&c.id).map(|_| " · a certificate waits for your yes").unwrap_or("");
                    Item::new(&c.id, &c.name).with_sub(&format!("{} · {} · may watch: {who}{waiting}", c.status.label(), kind_words(c)))
                })
                .collect(),
            Page::Recording(id) => {
                let days = self.port.rec_days(&id).unwrap_or_default();
                self.days = days.iter().map(|d| (d.day_start_ms, d.spans.last().map_or(d.day_start_ms + DAY_MS, |s| s.1))).collect();
                days.iter().map(|d| Item::new(&d.day_start_ms.to_string(), &d.label).with_sub(&format!("{} pictures · {} MB", d.frames, d.bytes.div_ceil(1 << 20)))).collect()
            }
            Page::Log(id) => self.port.rec_audit(&id).unwrap_or_default().iter().enumerate().map(|(i, r)| Item::new(&i.to_string(), &format!("{} · {}", r.time, r.who)).with_sub(&format!("{}{}", r.what, if r.ok { "" } else { " (refused)" }))).collect(),
            Page::Motion(id) => match self.port.motion_info(&id) {
                Some(mi) => mi
                    .zones
                    .iter()
                    .map(|z| Item::new(&format!("zone:{}", z.name), &format!("Zone {}", z.name)).with_sub(if z.include { "motion counts here" } else { "motion is ignored here" }))
                    .chain(mi.masks.iter().map(|z| Item::new(&format!("mask:{}", z.name), &format!("Mask {}", z.name)).with_sub("blacked out")))
                    .collect(),
                None => Vec::new(),
            },
            Page::Events(id) => {
                self.port.motion_events(&id, 0, u64::MAX, EVENT_ROWS).unwrap_or_default().iter().map(|e| Item::new(&e.id.to_string(), &e.label).with_sub(&format!("zone {} · strength {}{}", if e.zone.is_empty() { "-" } else { &e.zone }, e.score, match e.person { Some(true) => " · a person", _ => "" }))).collect()
            }
            Page::Playback(_) => Vec::new(),
        };
        self.list.set_items(items);
        if let Some(id) = keep {
            self.choose(&id);
        }
    }

    fn goto(&mut self, p: Page) {
        self.page = p;
        self.frame = None;
        self.list = {
            let mut l = ListView::new(A_LIST, Select::Single);
            l.pick.searchable = false;
            l
        };
        self.fill();
    }

    // ---- listening
    fn stop_listening(&mut self) {
        if let Some((id, _)) = self.listening.take() {
            self.port.listen(&id, false);
        }
    }

    /// The person leaves the management side (or the app): the sound stops at once.
    pub fn stop(&mut self) {
        self.stop_listening();
    }

    pub fn toggle_listen(&mut self) {
        if let Some((id, _)) = self.listening.take() {
            self.port.listen(&id, false);
            return self.say("Stopped listening.", true);
        }
        let Some(c) = self.chosen().cloned() else { return };
        let state = self.port.listen(&c.id, true);
        match state {
            Listen::Unavailable(why) => self.say(why, false),
            s => {
                self.listening = Some((c.id.clone(), s));
                self.say(format!("Listening to {}. The sound stops when you leave.", c.name), true);
            }
        }
    }

    pub fn tick(&mut self, now_ms: u64) {
        if let Some((id, _)) = self.listening.clone() {
            if self.listen_ms.is_none_or(|t| now_ms.saturating_sub(t) >= LISTEN_MS) {
                self.listen_ms = Some(now_ms);
                let s = self.port.listen(&id, true);
                if let Listen::Unavailable(why) = &s {
                    let why = why.clone();
                    self.listening = None;
                    self.say(why, false);
                } else {
                    self.listening = Some((id, s));
                }
            }
        }
        if self.page == Page::Cameras && self.form.is_none() && self.ask.is_none() && self.menu.is_none() && self.last_ms.is_none_or(|t| now_ms.saturating_sub(t) >= REFRESH_MS) {
            self.last_ms = Some(now_ms);
            self.reload();
        }
    }

    // ---- forms
    fn camera_form(&self, c: Option<&CamInfo>) -> ModalForm {
        let mut f = ModalForm::new(A_FORM, if c.is_some() { "Edit camera" } else { "Add a network camera" })
            .with_submit("Save")
            .with_note("The password goes to your vault and is never shown again.")
            .text("Name", c.map_or("", |c| c.name.as_str()), "what you call it")
            .required()
            .text("Address", c.map_or("", |c| c.address.as_str()), "rtsp://, rtsps://, http:// or https:// (no user name or password in it)")
            .required()
            .text("User", c.map_or("", |c| c.user.as_str()), "the camera's user name, if it has one")
            .secret("Password", if c.is_some_and(|c| c.has_password) { "empty keeps the stored one" } else { "the camera's password, if it has one" });
        if c.is_some_and(|c| c.has_password) {
            f = f.choice("Remove the stored password", &["No", "Yes"], 0, "Yes forgets it");
        }
        for p in &self.people {
            f = f.choice(&format!("{p} may watch"), &["No", "Yes"], usize::from(c.is_some_and(|c| c.allowed.contains(p))), "");
        }
        f
    }

    pub fn add_camera(&mut self) {
        let f = self.camera_form(None);
        self.form = Some((Edit::Camera(None), f));
    }

    pub fn edit_camera(&mut self) {
        let Some(c) = self.chosen().cloned() else { return };
        if c.kind == Kind::Usb {
            return self.say("This computer's own camera has no settings here.", false);
        }
        if !c.manage {
            return self.say(format!("Only {} (or an administrator) can change this camera.", c.owner), false);
        }
        let f = self.camera_form(Some(&c));
        self.form = Some((Edit::Camera(Some(c.id)), f));
    }

    fn submit_camera(&mut self, form: &mut ModalForm, replacing: &Option<String>) -> Result<(), String> {
        let has_pw = replacing.as_ref().and_then(|id| self.cams.iter().find(|c| &c.id == id)).is_some_and(|c| c.has_password);
        let base = if has_pw { 5 } else { 4 };
        let allowed: Vec<String> = self.people.iter().enumerate().filter(|(i, _)| form.choice_of(base + i) == 1).map(|(_, p)| p.clone()).collect();
        let cam = NewCam { name: form.value(0), address: form.value(1), user: form.value(2), allowed };
        let typed = form.raw(3);
        let password: Option<&str> = if has_pw && form.choice_of(4) == 1 {
            Some("")
        } else if typed.is_empty() {
            None
        } else {
            Some(&typed)
        };
        let said = self.port.save(replacing.as_deref(), &cam, password)?;
        form.clear_secrets();
        self.say(said, true);
        Ok(())
    }

    fn open_windows(&mut self, id: &str) {
        let Some(r) = self.port.rec_info(id) else { return };
        let f = ModalForm::new(A_FORM, "Recording windows and limits")
            .with_submit("Save")
            .with_note("Windows are used in Schedule mode, like: weekdays 08:00-18:00; sat 10:00-12:00")
            .text("Weekly windows", &r.windows.join("; "), "separated by semicolons, empty for none")
            .number("Keep days", &r.max_days.to_string(), Some(1.0), Some(MAX_KEEP_DAYS), "recordings older than this are deleted")
            .number("Most MB for this camera", &r.max_mb.to_string(), Some(1.0), None, "the oldest go first");
        self.form = Some((Edit::Windows(id.to_string()), f));
    }

    fn open_limits(&mut self) {
        let Some(l) = self.port.rec_limits() else { return };
        if !l.can_change {
            return self.say(format!("The limits for all cameras are an administrator's: all recordings together {} MB, {} MB of the disk kept free.", l.total_mb, l.min_free_mb), true);
        }
        let f = ModalForm::new(A_FORM, "Limits for all cameras")
            .with_submit("Save")
            .number("All recordings together (MB)", &l.total_mb.to_string(), Some(0.0), None, "0 is no limit")
            .number("Disk space to keep free (MB)", &l.min_free_mb.to_string(), Some(l.min_floor_mb as f64), None, &format!("at least {} MB", l.min_floor_mb));
        self.form = Some((Edit::Limits, f));
    }

    fn open_quiet(&mut self, id: &str) {
        let Some(mi) = self.port.motion_info(id) else { return };
        let f = ModalForm::new(A_FORM, "Quiet hours for alerts").with_submit("Save").text("Quiet hours", &mi.quiet, "22:00-06:30, empty for none");
        self.form = Some((Edit::Quiet(id.to_string()), f));
    }

    fn form_done(&mut self, e: FormEvent) {
        match e {
            FormEvent::Cancel => {
                if let Some((_, f)) = self.form.as_mut() {
                    f.clear_secrets();
                }
                self.form = None;
            }
            FormEvent::Submit => {
                let Some((edit, mut form)) = self.form.take() else { return };
                let r = match &edit {
                    Edit::Camera(id) => self.submit_camera(&mut form, id),
                    Edit::Windows(id) => {
                        let windows: Vec<String> = form.value(0).split(';').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
                        let ch = RecChange { windows: Some(windows), max_days: form.number_of(1).map(|n| n as u32), max_mb: form.number_of(2).map(|n| n as u64), ..RecChange::default() };
                        self.port.rec_set(id, &ch).map(|()| self.say("Saved.", true))
                    }
                    Edit::Limits => self.port.rec_limits_set(form.number_of(0).map(|n| n as u64), form.number_of(1).map(|n| n as u64)).map(|()| self.say("Saved the limits for all cameras.", true)),
                    Edit::Quiet(id) => self.port.motion_set(id, &MotionChange { quiet: Some(form.value(0)), ..MotionChange::default() }).map(|()| self.say("Saved.", true)),
                };
                match r {
                    Ok(()) => {
                        self.reload();
                        self.fill();
                    }
                    Err(e) => {
                        form.set_error(Some(&e));
                        self.form = Some((edit, form));
                    }
                }
            }
            _ => {}
        }
    }

    // ---- questions
    fn ask_remove(&mut self) {
        let Some(c) = self.chosen().cloned() else { return };
        if c.kind == Kind::Usb || !c.manage {
            return self.say(if c.kind == Kind::Usb { "This computer's own camera cannot be removed.".to_string() } else { format!("Only {} (or an administrator) can remove this camera.", c.owner) }, false);
        }
        let text = format!("Remove \u{201c}{}\u{201d}? Its saved password is forgotten and the people it was shared with lose it. Recordings already made stay until their time is up.", c.name);
        self.ask = Some((Ask::Remove(c.id), Dialog::ask(A_ASK, "Remove this camera?", &text, "Remove", true)));
    }

    fn ask_trust(&mut self) {
        let Some(c) = self.chosen().cloned() else { return };
        let Some(fp) = self.port.trust_waiting(&c.id) else { return self.say("No certificate of this camera waits for an answer.", false) };
        let text = format!("{} showed a certificate you have not trusted yet.\n\nIts fingerprint:\n{fp}\n\nOnly say yes if you know this is your camera. From then on it must show the same certificate.", c.name);
        self.ask = Some((Ask::Trust(c.id, fp), Dialog::ask(A_ASK, "Trust this camera's certificate?", &text, "Trust it", false)));
    }

    fn ask_export(&mut self) {
        let Page::Playback(id) = self.page.clone() else { return };
        let Some((_, start, end)) = self.frame.clone() else { return };
        let text = "Exporting copies this day's pictures, decrypted, into your folder. Anyone who can open that folder can then watch them. The export is written in the camera's log.";
        self.ask = Some((Ask::Export(id, start, end), Dialog::ask(A_ASK, "Export this day?", text, "Export", false)));
    }

    fn ask_shape(&mut self) {
        let Page::Motion(id) = self.page.clone() else { return };
        let Some(row) = self.list.cursor_id().map(str::to_string) else { return };
        let (mask, name) = match row.split_once(':') {
            Some(("mask", n)) => (true, n.to_string()),
            Some((_, n)) => (false, n.to_string()),
            None => return,
        };
        let text = format!("Remove the {} \u{201c}{name}\u{201d}?", if mask { "mask" } else { "zone" });
        self.ask = Some((Ask::Shape(id, mask, name), Dialog::ask(A_ASK, "Remove this shape?", &text, "Remove", true)));
    }

    fn run_ask(&mut self) {
        let Some((what, _)) = self.ask.take() else { return };
        let r: Result<String, String> = match what {
            Ask::Remove(id) => self.port.remove(&id).map(|()| "Removed.".to_string()),
            Ask::Trust(id, fp) => self.port.trust_approve(&id, &fp),
            Ask::Export(id, from, to) => self.port.rec_export(&id, from, to, true),
            Ask::Shape(id, mask, name) => self.port.motion_shape_remove(&id, mask, &name).map(|()| "Removed.".to_string()),
        };
        match r {
            Ok(t) => self.say(t, true),
            Err(e) => self.say(e, false),
        }
        self.reload();
    }

    fn ask_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Key(UiKey::Char('y')) => return self.run_ask(),
            UiEvent::Key(UiKey::Char('n')) => {
                self.ask = None;
                return;
            }
            _ => {}
        }
        let r = match (ev, self.ask.as_mut().map(|a| &mut a.1)) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Pointer(p), Some(d)) => {
                d.pointer(p);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(id) if id == "confirm" => self.run_ask(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.ask = None,
            _ => {}
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some((_, form)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        self.form_done(r);
    }

    // ---- recordings and motion
    fn cycle_rec(&mut self, id: &str) {
        let Some(r) = self.port.rec_info(id) else { return };
        let next = match r.mode {
            RecMode::Off => RecMode::Continuous,
            RecMode::Continuous => RecMode::Schedule,
            RecMode::Schedule => RecMode::Off,
        };
        match self.port.rec_set(id, &RecChange { mode: Some(next), ..RecChange::default() }) {
            Ok(()) => self.say(match next {
                RecMode::Off => "Recording is off.",
                RecMode::Continuous => "Recording all the time. A red sign shows on every screen.",
                RecMode::Schedule => "Recording in its weekly windows.",
            }, true),
            Err(e) => self.say(e, false),
        }
    }

    fn change_motion(&mut self, id: &str, f: impl FnOnce(&crate::admin::Info) -> MotionChange, words: &str) {
        let Some(mi) = self.port.motion_info(id) else { return };
        match self.port.motion_set(id, &f(&mi)) {
            Ok(()) => self.say(words, true),
            Err(e) => self.say(e, false),
        }
    }

    fn cycle_motion(&mut self, id: &str) {
        self.change_motion(
            id,
            |mi| MotionChange {
                mode: Some(match mi.mode {
                    MotionMode::Off => MotionMode::Watched,
                    MotionMode::Watched => MotionMode::Always,
                    MotionMode::Always => MotionMode::Off,
                }),
                ..MotionChange::default()
            },
            "Changed how motion is watched.",
        );
    }

    fn open_day(&mut self) {
        let Page::Recording(id) = self.page.clone() else { return };
        let Some(start) = self.list.cursor_id().and_then(|s| s.parse::<u64>().ok()) else { return };
        let end = self.days.iter().find(|d| d.0 == start).map_or(start + DAY_MS, |d| d.1);
        if let Err(e) = self.port.rec_play_start(&id, start) {
            return self.say(e, false);
        }
        match self.port.rec_frame(&id, start, RecSeek::AtOrAfter) {
            Ok(Some(f)) => {
                self.page = Page::Playback(id);
                self.frame = Some((f, start, end));
            }
            Ok(None) => self.say("There are no pictures on that day.", false),
            Err(e) => self.say(e, false),
        }
    }

    fn step_play(&mut self, seek: RecSeek) {
        let Page::Playback(id) = self.page.clone() else { return };
        let Some((f, start, end)) = self.frame.clone() else { return };
        match self.port.rec_frame(&id, f.ts_ms, seek) {
            Ok(Some(n)) => self.frame = Some((n, start, end)),
            Ok(None) => self.say(if seek == RecSeek::Before { "That is the first picture." } else { "That is the last picture." }, true),
            Err(e) => self.say(e, false),
        }
    }

    /// One step back: the page before, or leave.
    /// F-SDK-7906: the pointer over the drawing picture: a finished drag adds a zone or a mask named after the next free number, through the port (the core
    /// audits it); a drag too small says so and stays in the mode. To remove the feature: delete `drawing`, `picture`, the two buttons and this method.
    fn draw_pointer(&mut self, p: &iyakki_ui_sdk::event::Pointer, id: &str) {
        let pic = self.picture.get();
        let Some((mask, d)) = self.drawing.as_mut() else { return };
        let mask = *mask;
        let mut replace: Option<(String, Vec<(f32, f32)>)> = None;
        let done: Option<Vec<(f32, f32)>> = match d {
            Drawer::Rect(d) => match d.feed(p, pic) {
                DragEvent::Done(shape) => Some(shape.corners().to_vec()),
                DragEvent::TooSmall => {
                    self.say("That drag was too small to be a shape: drag across a part of the picture.", false);
                    None
                }
                _ => None,
            },
            Drawer::Free(d) => match d.feed(p, pic) {
                PolyEvent::Closed(points) => Some(points),
                PolyEvent::TooFew => {
                    self.say("A shape needs at least three points: tap more of the picture, then the first point.", false);
                    None
                }
                _ => None,
            },
            Drawer::Edit(name, d) => {
                // F-SDK-9301: a lift after a carried corner saves the corners in place (the core audits the replace); a press or a move alone only shows
                if matches!(d.feed(p, pic), PolyEvent::Moved(_)) && p.phase == iyakki_ui_sdk::event::Phase::Up {
                    replace = Some((name.clone(), d.points().to_vec()));
                }
                None
            }
        };
        if let Some((name, points)) = replace {
            match self.port.motion_shape_replace(id, mask, &name, &points) {
                Ok(()) => {
                    self.say(format!("Moved a corner of {} {name}.", if mask { "the mask" } else { "the zone" }), true);
                    self.reload();
                }
                Err(e) => self.say(e, false),
            }
        }
        if let Some(points) = done {
            self.add_shape(id, mask, &points);
        }
    }

    /// F-SDK-7906 and F-SDK-9301: add the finished shape named after the next free number, through the port (the core audits it).
    fn add_shape(&mut self, id: &str, mask: bool, points: &[(f32, f32)]) {
        let info = self.port.motion_info(id);
        let taken: Vec<String> = info.map(|mi| (if mask { mi.masks } else { mi.zones }).into_iter().map(|s| s.name).collect()).unwrap_or_default();
        let word = if mask { "Mask" } else { "Zone" };
        let name = (1..).map(|n| format!("{word} {n}")).find(|n| !taken.contains(n)).unwrap_or_default();
        self.drawing = None;
        match self.port.motion_shape_add(id, mask, &name, true, points) {
            Ok(()) => {
                self.say(format!("Added {} {name}.", if mask { "the mask" } else { "the zone" }), true);
                self.reload();
            }
            Err(e) => self.say(e, false),
        }
    }

    fn back(&mut self) -> Leave {
        match self.page.clone() {
            Page::Cameras => {
                self.stop();
                Leave::Back
            }
            Page::Playback(id) => {
                self.goto(Page::Recording(id));
                Leave::Stay
            }
            Page::Log(id) => {
                self.goto(Page::Recording(id));
                Leave::Stay
            }
            Page::Events(id) => {
                self.goto(Page::Motion(id));
                Leave::Stay
            }
            Page::Recording(_) | Page::Motion(_) => {
                self.goto(Page::Cameras);
                Leave::Stay
            }
        }
    }

    fn open_page(&mut self, rec: bool) {
        let Some(c) = self.chosen().cloned() else { return };
        if c.kind == Kind::Usb {
            return self.say("This computer's own camera is not recorded or watched here.", false);
        }
        if !c.manage {
            return self.say(format!("Only {} (or an administrator) can use the {} page of this camera.", c.owner, if rec { "recordings" } else { "motion" }), false);
        }
        self.stop_listening();
        self.goto(if rec { Page::Recording(c.id) } else { Page::Motion(c.id) });
    }

    /// The More menu: a row runs the action of the button that did not fit.
    fn menu_event(&mut self, ev: &UiEvent) -> Leave {
        let r = match (ev, self.menu.as_mut()) {
            (UiEvent::Action(a), Some(d)) if d.owns(*a) => d.action(*a),
            (UiEvent::Key(k), Some(d)) => d.key(*k),
            (UiEvent::KeyMod(k, m), Some(d)) => d.key_mod(*k, m.shift),
            (UiEvent::Wheel(n), Some(d)) => {
                d.wheel(*n);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(a) => {
                self.menu = None;
                match Dialog::choice_of(&a).and_then(|i| self.more.get(i).map(|m| m.1)) {
                    Some(action) => return self.event(&UiEvent::Action(action)),
                    None => {}
                }
            }
            DialogEvent::Cancel => self.menu = None,
            _ => {}
        }
        Leave::Stay
    }

    pub fn event(&mut self, ev: &UiEvent) -> Leave {
        if self.form.is_some() {
            self.form_event(ev);
            return Leave::Stay;
        }
        if self.menu.is_some() {
            return self.menu_event(ev);
        }
        if self.ask.is_some() {
            self.ask_event(ev);
            return Leave::Stay;
        }
        let id = match &self.page {
            Page::Recording(i) | Page::Playback(i) | Page::Log(i) | Page::Motion(i) | Page::Events(i) => i.clone(),
            Page::Cameras => String::new(),
        };
        // F-SDK-7906: while a shape is being drawn Esc leaves the drawing (not the page) and the pointer goes to the widget
        if self.drawing.is_some() {
            match ev {
                UiEvent::Key(UiKey::Esc) => {
                    self.drawing = None;
                    return Leave::Stay;
                }
                UiEvent::Pointer(p) => {
                    self.draw_pointer(p, &id);
                    return Leave::Stay;
                }
                // F-SDK-9301: a free polygon: Backspace takes the last point back, Enter closes a shape of three points or more
                UiEvent::Key(UiKey::Backspace) | UiEvent::Key(UiKey::Enter) => {
                    let enter = matches!(ev, UiEvent::Key(UiKey::Enter));
                    let mut closed = None;
                    if let Some((mask, Drawer::Free(d))) = self.drawing.as_mut() {
                        if enter && d.points().len() >= 3 {
                            closed = Some((*mask, d.points().to_vec()));
                        } else if enter {
                            self.say("A shape needs at least three points.", false);
                        } else {
                            d.undo();
                        }
                    }
                    if let Some((mask, points)) = closed {
                        self.add_shape(&id, mask, &points);
                    }
                    return Leave::Stay;
                }
                _ => {}
            }
        }
        match ev {
            UiEvent::Action(A_DRAW_ZONE) if matches!(self.page, Page::Motion(_)) => self.start_drawing(false, &id),
            UiEvent::Action(A_DRAW_MASK) if matches!(self.page, Page::Motion(_)) => self.start_drawing(true, &id),
            UiEvent::Action(A_DRAW_FREE_ZONE) if matches!(self.page, Page::Motion(_)) => self.start_free_drawing(false, &id),
            UiEvent::Action(A_DRAW_FREE_MASK) if matches!(self.page, Page::Motion(_)) => self.start_free_drawing(true, &id),
            UiEvent::Action(A_MOVE_CORNER) if matches!(self.page, Page::Motion(_)) => self.start_corner_edit(&id),
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => return self.back(),
            UiEvent::Action(A_DISMISS) => self.status = None,
            UiEvent::Action(A_MORE) => {
                let labels: Vec<&str> = self.more.iter().map(|m| m.0.as_str()).collect();
                if !labels.is_empty() {
                    self.menu = Some(Dialog::choose(A_MENU, "More", &labels));
                }
            }
            UiEvent::Action(A_ADD) | UiEvent::Key(UiKey::Char('a')) if self.page == Page::Cameras => self.add_camera(),
            UiEvent::Action(A_EDIT) | UiEvent::Key(UiKey::Char('e')) if self.page == Page::Cameras => self.edit_camera(),
            UiEvent::Action(A_REMOVE) | UiEvent::Key(UiKey::Char('x')) if self.page == Page::Cameras => self.ask_remove(),
            UiEvent::Action(A_TRUST) | UiEvent::Key(UiKey::Char('t')) if self.page == Page::Cameras => self.ask_trust(),
            UiEvent::Action(A_LISTEN) | UiEvent::Key(UiKey::Char('l')) if self.page == Page::Cameras => self.toggle_listen(),
            UiEvent::Action(A_REC) | UiEvent::Key(UiKey::Char('r')) if self.page == Page::Cameras => self.open_page(true),
            UiEvent::Action(A_MOTION) | UiEvent::Key(UiKey::Char('m')) if self.page == Page::Cameras => self.open_page(false),
            UiEvent::Action(A_MODE) | UiEvent::Key(UiKey::Char('m')) if matches!(self.page, Page::Recording(_)) => self.cycle_rec(&id),
            UiEvent::Action(A_MODE) | UiEvent::Key(UiKey::Char('m')) if matches!(self.page, Page::Motion(_)) => self.cycle_motion(&id),
            UiEvent::Action(A_WINDOWS) if matches!(self.page, Page::Recording(_)) => self.open_windows(&id),
            UiEvent::Action(A_LIMITS) if matches!(self.page, Page::Recording(_)) => self.open_limits(),
            UiEvent::Action(A_LOG) if matches!(self.page, Page::Recording(_)) => self.goto(Page::Log(id)),
            UiEvent::Action(A_OPEN_DAY) | UiEvent::Key(UiKey::Enter) if matches!(self.page, Page::Recording(_)) => self.open_day(),
            UiEvent::Action(A_EARLIER) | UiEvent::Key(UiKey::Left) if matches!(self.page, Page::Playback(_)) => self.step_play(RecSeek::Before),
            UiEvent::Action(A_LATER) | UiEvent::Key(UiKey::Right) if matches!(self.page, Page::Playback(_)) => self.step_play(RecSeek::After),
            UiEvent::Action(A_EXPORT) if matches!(self.page, Page::Playback(_)) => self.ask_export(),
            UiEvent::Action(A_SENS_DOWN) if matches!(self.page, Page::Motion(_)) => self.change_motion(&id, |mi| MotionChange { sensitivity: Some(mi.sensitivity.saturating_sub(1).max(1)), ..MotionChange::default() }, "Less sensitive."),
            UiEvent::Action(A_SENS_UP) if matches!(self.page, Page::Motion(_)) => self.change_motion(&id, |mi| MotionChange { sensitivity: Some(mi.sensitivity.saturating_add(1).min(10)), ..MotionChange::default() }, "More sensitive."),
            UiEvent::Action(A_ALERTS) if matches!(self.page, Page::Motion(_)) => self.change_motion(&id, |mi| MotionChange { alerts_on: Some(!mi.alerts_on), ..MotionChange::default() }, "Changed the alerts."),
            UiEvent::Action(A_MASK_STORE) if matches!(self.page, Page::Motion(_)) => self.change_motion(&id, |mi| MotionChange { mask_storage: Some(!mi.mask_storage), ..MotionChange::default() }, "Changed whether masks are black in recordings."),
            UiEvent::Action(A_QUIET) if matches!(self.page, Page::Motion(_)) => self.open_quiet(&id),
            UiEvent::Action(A_EVENTS) if matches!(self.page, Page::Motion(_)) => self.goto(Page::Events(id)),
            UiEvent::Action(A_SHAPE_REMOVE) if matches!(self.page, Page::Motion(_)) => self.ask_shape(),
            UiEvent::Wheel(n) => {
                self.list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                self.list.gesture(g);
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
            }
            UiEvent::Key(k) => {
                self.list.key(*k);
            }
            _ => {}
        }
        Leave::Stay
    }

    // ---- drawing
    /// The facts of a page as wrapped lines in at most `max_h` of height: what does not fit ends in an ellipsis, and the whole text is the value of one control named
    /// Details, so it is never lost (at the largest text size on a phone the buttons and the list must stay on the page).
    fn lines(c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32, max_h: f32, texts: &[String]) -> f32 {
        let small = m.size(TypeRole::Small);
        let all: Vec<String> = texts.iter().flat_map(|t| wrap(c, small, TextStyle::Regular, t, w)).collect();
        let room = ((max_h / m.leading(small)).floor() as usize).max(1);
        let mut at = y;
        for (i, l) in all.iter().enumerate().take(room) {
            let last = i + 1 == room && all.len() > room;
            let shown = if last { fit(c, small, &format!("{l} \u{2026}"), TextStyle::Regular, w) } else { l.clone() };
            c.text(x, at, small, th.muted, &shown, TextStyle::Regular);
            at += m.leading(small);
        }
        if !all.is_empty() {
            c.hit(Rect::new(x, y, w, (at - y).max(m.leading(small))), iyakki_ui_sdk::canvas::Hit::new(A_DISMISS + 1, "Details", iyakki_ui_sdk::canvas::Role::Text).with_value(texts.join(" ")));
        }
        at
    }

    pub fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (x, w) = (area.x, area.w);
        let gap = m.gap(Space::Md);
        let body = m.size(TypeRole::Body);
        let mut y = area.y;
        let title = match &self.page {
            Page::Cameras => "Manage cameras".to_string(),
            Page::Recording(id) | Page::Playback(id) | Page::Log(id) | Page::Motion(id) | Page::Events(id) => {
                let name = self.cams.iter().find(|c| &c.id == id).map_or(id.clone(), |c| c.name.clone());
                match &self.page {
                    Page::Recording(_) => format!("Recordings \u{b7} {name}"),
                    Page::Playback(_) => format!("Playback \u{b7} {name}"),
                    Page::Log(_) => format!("Who looked \u{b7} {name}"),
                    Page::Motion(_) => format!("Motion \u{b7} {name}"),
                    _ => format!("Motion events \u{b7} {name}"),
                }
            }
        };
        let t = fit(c, m.size(TypeRole::Title), &title, TextStyle::Bold, w);
        c.text(x, y, m.size(TypeRole::Title), th.text, &t, TextStyle::Bold);
        y += m.leading(m.size(TypeRole::Title)) + gap;

        // facts of the page and its buttons
        let mut specs: Vec<ButtonSpec> = Vec::new();
        let mut facts: Vec<String> = Vec::new();
        match &self.page {
            Page::Cameras => {
                let chosen = self.chosen().cloned();
                let have = chosen.is_some();
                let waiting = chosen.as_ref().is_some_and(|c| self.port.trust_waiting(&c.id).is_some());
                let listening_here = self.listening.as_ref().map(|l| l.0.clone());
                let on = listening_here.is_some();
                specs.push(ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new("Add camera", A_ADD, true) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("e"), ..ButtonSpec::new("Edit", A_EDIT, false) });
                specs.push(ButtonSpec { enabled: have, danger: true, key_hint: Some("x"), ..ButtonSpec::new("Remove", A_REMOVE, false) });
                if waiting {
                    specs.push(ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Trust certificate", A_TRUST, false) });
                }
                specs.push(ButtonSpec { enabled: have || on, key_hint: Some("l"), ..ButtonSpec::new(if on { "Stop listening" } else { "Listen" }, A_LISTEN, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("r"), ..ButtonSpec::new("Recordings", A_REC, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("m"), ..ButtonSpec::new("Motion", A_MOTION, false) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back to the pictures", A_BACK, false) });
                if let Some((id, l)) = &self.listening {
                    let name = self.cams.iter().find(|c| &c.id == id).map_or(id.as_str(), |c| c.name.as_str());
                    facts.push(match l {
                        Listen::Playing => format!("Listening to {name}: the sound is playing."),
                        Listen::Waiting => format!("Listening to {name}: waiting for the camera's sound."),
                        _ => format!("Listening to {name}."),
                    });
                }
            }
            Page::Recording(id) => {
                if let Some(r) = self.port.rec_info(id) {
                    facts.push(format!("{} Mode: {}.", r.state, match r.mode {
                        RecMode::Off => "off",
                        RecMode::Continuous => "all the time",
                        RecMode::Schedule => "weekly windows",
                    }));
                    if !r.windows.is_empty() {
                        facts.push(format!("Windows: {}.", r.windows.join("; ")));
                    }
                    facts.push(format!("Kept: {} days, at most {} MB for this camera; now {} pictures stretches, {} MB. {}", r.max_days, r.max_mb, r.segments, r.bytes.div_ceil(1 << 20), r.key_note));
                    if r.problem {
                        facts.push("Recording stopped by a problem that needs you (see the state above).".into());
                    }
                }
                if let Some(l) = self.port.rec_limits() {
                    facts.push(format!("All cameras together: {} MB, {} MB of the disk kept free.", l.total_mb, l.min_free_mb));
                }
                let have = !self.list.items().is_empty();
                specs.push(ButtonSpec { key_hint: Some("m"), ..ButtonSpec::new("Change recording mode", A_MODE, true) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Windows and limits", A_WINDOWS, false) });
                specs.push(ButtonSpec { enabled: have, key_hint: Some("Enter"), ..ButtonSpec::new("Watch the chosen day", A_OPEN_DAY, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Who looked", A_LOG, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Limits for all cameras", A_LIMITS, false) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) });
            }
            Page::Playback(_) => {
                specs.push(ButtonSpec { key_hint: Some("Left"), ..ButtonSpec::new("Earlier", A_EARLIER, false) });
                specs.push(ButtonSpec { key_hint: Some("Right"), ..ButtonSpec::new("Later", A_LATER, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Export this day", A_EXPORT, true) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) });
            }
            Page::Log(_) | Page::Events(_) => specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) }),
            Page::Motion(id) => {
                if let Some(mi) = self.port.motion_info(id) {
                    facts.push(format!("{} Mode: {}. Sensitivity {} of 10.", mi.state, match mi.mode {
                        MotionMode::Off => "off",
                        MotionMode::Watched => "while watched or recorded",
                        MotionMode::Always => "all the time",
                    }, mi.sensitivity));
                    facts.push(format!("Alerts are {}{}. Masks are {} in recordings and snapshots. {}", if mi.alerts_on { "on" } else { "off" }, if mi.quiet.is_empty() { String::new() } else { format!(", quiet {}", mi.quiet) }, if mi.mask_storage { "black" } else { "not applied" }, mi.person_note));
                }
                specs.push(ButtonSpec { key_hint: Some("m"), ..ButtonSpec::new("Change mode", A_MODE, true) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Less sensitive", A_SENS_DOWN, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("More sensitive", A_SENS_UP, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Alerts on or off", A_ALERTS, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Masks in recordings", A_MASK_STORE, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Quiet hours", A_QUIET, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Events", A_EVENTS, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Draw a zone", A_DRAW_ZONE, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Draw a mask", A_DRAW_MASK, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Draw a free zone", A_DRAW_FREE_ZONE, false) });
                specs.push(ButtonSpec { ..ButtonSpec::new("Draw a free mask", A_DRAW_FREE_MASK, false) });
                specs.push(ButtonSpec { enabled: !self.list.items().is_empty(), ..ButtonSpec::new("Move a corner", A_MOVE_CORNER, false) });
                specs.push(ButtonSpec { enabled: !self.list.items().is_empty(), danger: true, ..ButtonSpec::new("Remove shape", A_SHAPE_REMOVE, false) });
                specs.push(ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Back", A_BACK, false) });
            }
        }
        y = Self::lines(c, th, m, x, y, w, area.h / FACTS_SHARE, &facts) + if facts.is_empty() { 0.0 } else { gap };
        let (end, shown) = button_flow_more(c, th, m, Rect::new(x, y, w, (area.bottom() - y).max(0.0)), &specs, area.h / BUTTONS_SHARE, "More", A_MORE);
        self.more = specs.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
        y = end.bottom + gap;

        if let Some((text, good)) = self.status.clone() {
            let small = m.size(TypeRole::Small);
            let top = y;
            for l in wrap(c, small, TextStyle::Regular, &text, w) {
                c.text(x, y, small, if good { th.ok } else { th.err }, &l, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, w, (y - top).max(m.min_target())), iyakki_ui_sdk::canvas::Hit::new(A_DISMISS, "Dismiss message", iyakki_ui_sdk::canvas::Role::Button).with_value(text));
            y += gap;
        }
        let room = Rect::new(x, y, w, (area.bottom() - y).max(0.0));
        match &self.page {
            Page::Playback(_) => self.draw_frame(c, th, m, room),
            Page::Motion(id) if self.drawing.is_some() => self.draw_drawing(c, th, m, room, &id.clone()),
            _ => {
                if self.list.items().is_empty() {
                    let msg = match &self.page {
                        Page::Cameras => "No cameras yet. Add a network camera, or plug in a USB one.",
                        Page::Recording(_) => "Nothing is recorded yet.",
                        Page::Log(_) => "Nobody has looked yet.",
                        Page::Motion(_) => "No zones or masks.",
                        _ => "No motion events yet.",
                    };
                    c.text(x, y, body, th.dim, msg, TextStyle::Regular);
                }
                self.list.draw(c, th, m, room);
                if matches!(self.page, Page::Events(_)) && self.list.items().len() >= EVENT_ROWS {
                    let small = m.size(TypeRole::Small);
                    c.text(room.x, room.bottom() - m.leading(small), small, th.muted, &format!("Showing the newest {EVENT_ROWS} events."), TextStyle::Regular);
                }
            }
        }
        if let Some((_, f)) = &self.form {
            f.run(self.now_ms);
            f.draw(c, th, m, Rect::new(0.0, 0.0, area.right() + area.x, area.bottom() + area.y));
        }
        if let Some((_, d)) = &self.ask {
            d.run(self.now_ms);
            d.draw(c, th, m, Rect::new(0.0, 0.0, area.right() + area.x, area.bottom() + area.y));
        }
        if let Some(d) = &self.menu {
            d.run(self.now_ms);
            d.draw(c, th, m, Rect::new(0.0, 0.0, area.right() + area.x, area.bottom() + area.y));
        }
    }

    /// F-SDK-7906: the picture to draw on: the newest recorded picture of the camera when there is one, else a plain well; the widget registers it as one
    /// named region and draws the band. The rectangle is kept for the pointer. A line above says what to do.
    fn draw_drawing(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, room: Rect, id: &str) {
        let body = m.size(TypeRole::Body);
        let mask = self.drawing.as_ref().is_some_and(|d| d.0);
        let free = matches!(self.drawing, Some((_, Drawer::Free(_))));
        let line = match (free, mask) {
            _ if matches!(self.drawing, Some((_, Drawer::Edit(..)))) => "Drag a corner to its new place; it is saved when you let go. Esc stops.",
            (true, true) => "Tap the corners of the part to black out, then the first one (or Enter) to close. Backspace takes a point back. Esc stops.",
            (true, false) => "Tap the corners of the part to watch, then the first one (or Enter) to close. Backspace takes a point back. Esc stops.",
            (false, true) => "Drag across the part of the picture to black out. Esc stops.",
            (false, false) => "Drag across the part of the picture to watch. Esc stops.",
        };
        c.text(room.x, room.y, body, th.text, line, TextStyle::Regular);
        let top = room.y + m.leading(body) + m.gap(Space::Sm);
        let area = Rect::new(room.x, top, room.w, (room.bottom() - top).max(0.0));
        // the newest recorded picture, kept to its own shape; without one the whole area is the picture
        let pic = match self.still(id) {
            Some(f) => {
                let r = contain(area, f.width, f.height);
                let img = Image { format: ImageFormat::Rgba, width: f.width, height: f.height, seq: f.ts_ms, data: f.rgba.clone() };
                c.image(r, &img);
                r
            }
            None => {
                c.rrect(area, m.radius(Radius::Md), th.well);
                area
            }
        };
        self.picture.set(pic);
        match &self.drawing {
            Some((_, Drawer::Rect(d))) => d.draw(c, th, pic, "Draw on the picture"),
            Some((_, Drawer::Free(d))) => d.draw(c, th, pic, "Draw on the picture"),
            Some((_, Drawer::Edit(_, d))) => d.draw(c, th, pic, "Draw on the picture"),
            None => {}
        }
    }

    /// The newest recorded picture of a camera, if the port has one (a still is only read, never kept).
    fn still(&self, _id: &str) -> Option<&PlayFrame> {
        self.still.as_ref()
    }

    /// F-SDK-9302: the picture to draw on: the camera's live still when the port gives one, else the newest recorded picture, else none.
    fn backdrop(&mut self, id: &str) -> Option<PlayFrame> {
        self.port.live_still(id).ok().flatten().or_else(|| self.port.rec_frame(id, u64::MAX, RecSeek::Before).ok().flatten())
    }

    /// Enter the drawing mode and read the camera's newest recorded picture once (the backdrop); a camera with none is drawn on a plain well.
    fn start_drawing(&mut self, mask: bool, id: &str) {
        self.still = self.backdrop(id);
        self.drawing = Some((mask, Drawer::Rect(DragShape::new())));
    }

    /// F-SDK-9301: carry a corner of the zone or the mask the cursor is on: the backdrop is read once and the shape's own corners are loaded.
    fn start_corner_edit(&mut self, id: &str) {
        let Some(row) = self.list.cursor_id().map(str::to_string) else { return };
        let (mask, name) = match row.split_once(':') {
            Some(("mask", n)) => (true, n.to_string()),
            Some((_, n)) => (false, n.to_string()),
            None => return,
        };
        let Some(mi) = self.port.motion_info(id) else { return };
        let Some(shape) = (if mask { mi.masks } else { mi.zones }).into_iter().find(|s| s.name == name) else {
            self.say("That shape is not there any more.", false);
            return;
        };
        self.still = self.backdrop(id);
        self.drawing = Some((mask, Drawer::Edit(name, PolyShape::editing(shape.points))));
    }

    /// F-SDK-9301: the same, for a free polygon (tap the points, tap the first one or press Enter to close).
    fn start_free_drawing(&mut self, mask: bool, id: &str) {
        self.still = self.backdrop(id);
        self.drawing = Some((mask, Drawer::Free(PolyShape::new())));
    }

    fn draw_frame(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, room: Rect) {
        let Some((f, _, _)) = &self.frame else { return };
        let body = m.size(TypeRole::Body);
        c.text(room.x, room.y, body, th.text, &f.label, TextStyle::Bold);
        let top = room.y + m.leading(body) + m.gap(Space::Sm);
        let box_ = Rect::new(room.x, top, room.w, (room.bottom() - top).min(m.em(PLAY_EM)).max(0.0));
        if f.width > 0 && f.height > 0 && f.rgba.len() == f.width as usize * f.height as usize * 4 {
            let img = Image { format: ImageFormat::Rgba, width: f.width, height: f.height, seq: f.ts_ms, data: f.rgba.clone() };
            c.image(contain(box_, f.width, f.height), &img);
        }
    }
}

/// The tools for the management side. The reads only say what the person may see anyway (no password, no certificate secret, no picture). Every one that changes something asks
/// (the core's card is shown first); opening a form or a question on the person's screen is free because only the person's own answer does anything there: no tool takes a password
/// (the person types it in the masked field), trusts a certificate or exports a recording.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let id = "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}";
    vec![
        ToolSpec::new("cameras_admin_list", "List the saved cameras with their owner, who else may watch, their state and whether a certificate waits for the person's yes; never a password", none, false),
        ToolSpec::new("cameras_admin_recordings", "Say how a camera is recorded (mode, windows, limits) and list its recorded days (id of the camera; owner only)", id, false),
        ToolSpec::new("cameras_admin_motion", "Say how a camera is watched for motion (mode, sensitivity, alerts, zones, masks) (id of the camera; owner only)", id, false),
        ToolSpec::new(
            "cameras_admin_form",
            "Open the form to add a network camera (no id) or to edit one (id) on the person's screen, with name, address and user filled in; the person types the password and presses Save",
            "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}}}",
            false,
        ),
        ToolSpec::new("cameras_admin_trust_open", "Open the question about a waiting certificate on the person's screen (id of the camera); only the person's yes trusts it", id, false),
        ToolSpec::new("cameras_admin_export_open", "Open the recordings page of a camera on the person's screen to export a day; the export asks the person in a question of its own (id of the camera)", id, false),
        ToolSpec::new("cameras_admin_remove", "Remove a saved network camera (id of the camera; its owner or an administrator)", id, true),
        ToolSpec::new(
            "cameras_admin_access",
            "Let a person watch a camera or stop them (id of the camera, person, allow true or false); the camera's other settings and its password stay",
            "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"person\":{\"type\":\"string\"},\"allow\":{\"type\":\"boolean\"}},\"required\":[\"id\",\"person\",\"allow\"]}",
            true,
        ),
        ToolSpec::new("cameras_admin_listen", "Listen to a camera's sound on the speaker, or stop (id of the camera, on true or false)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"on\":{\"type\":\"boolean\"}},\"required\":[\"id\",\"on\"]}", true),
        ToolSpec::new("cameras_admin_recording", "Set how a camera is recorded: off, continuous or schedule (id of the camera, mode; owner only)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"mode\":{\"type\":\"string\"}},\"required\":[\"id\",\"mode\"]}", true),
        ToolSpec::new("cameras_admin_shape_points", "Replace the corners of a zone or a mask that is already saved (id of the camera, kind zone or mask, name, points as `x,y;x,y;...` in shares of the picture from 0 to 1, three or more; owner only)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"},\"points\":{\"type\":\"string\"}},\"required\":[\"id\",\"kind\",\"name\",\"points\"]}", true),
        ToolSpec::new("cameras_admin_watching", "Set how a camera is watched for motion: off, watched or always (id of the camera, mode; owner only)", "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"},\"mode\":{\"type\":\"string\"}},\"required\":[\"id\",\"mode\"]}", true),
    ]
}

impl Admin {
    fn pick(&mut self, id: &str) -> Result<CamInfo, String> {
        self.reload();
        let c = self.cams.iter().find(|c| c.id == id).cloned().ok_or("There is no camera with that id.")?;
        self.goto(Page::Cameras);
        self.choose(id);
        Ok(c)
    }

    fn said(&self) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok("Done.".into()),
        }
    }

    /// Run one of the management tools (what the person's assistant asked); every change goes through the same calls the screen's controls use.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let id = args.str("id").unwrap_or("").to_string();
        self.status = None;
        match tool {
            "cameras_admin_list" => {
                self.reload();
                if self.cams.is_empty() {
                    return Ok("No cameras.".into());
                }
                let rows: Vec<String> = self
                    .cams
                    .clone()
                    .iter()
                    .map(|c| {
                        let waiting = if self.port.trust_waiting(&c.id).is_some() { ", a certificate waits for the person's yes" } else { "" };
                        let who = if c.kind == Kind::Usb { String::new() } else { format!(", owner {}, may watch: {}", c.owner, if c.allowed.is_empty() { "nobody else".to_string() } else { c.allowed.join(", ") }) };
                        format!("{}: {} ({}, {}{who}{}{waiting})", c.id, c.name, if c.kind == Kind::Usb { "USB" } else { "network" }, c.status.label(), if c.has_password { ", has a password" } else { "" })
                    })
                    .collect();
                Ok(rows.join("\n"))
            }
            "cameras_admin_recordings" => {
                let c = self.pick(&id)?;
                let r = self.port.rec_info(&c.id).ok_or("This camera cannot be recorded here.")?;
                if !r.owner {
                    return Err(format!("Only {} (or an administrator) can see the recordings of this camera.", c.owner));
                }
                let days = self.port.rec_days(&c.id)?;
                Ok(format!("{}\nWindows: {}\nKept {} days, at most {} MB.\n{}", r.state, if r.windows.is_empty() { "none".to_string() } else { r.windows.join("; ") }, r.max_days, r.max_mb, if days.is_empty() { "No recorded days.".to_string() } else { days.iter().map(|d| format!("{}: {} pictures", d.label, d.frames)).collect::<Vec<_>>().join("\n") }))
            }
            "cameras_admin_motion" => {
                let c = self.pick(&id)?;
                let mi = self.port.motion_info(&c.id).ok_or("This camera is not watched for motion here.")?;
                if !mi.owner {
                    return Err(format!("Only {} (or an administrator) can see how this camera is watched.", c.owner));
                }
                Ok(format!("{}\nSensitivity {} of 10. Alerts {}. Zones: {}. Masks: {}.", mi.state, mi.sensitivity, if mi.alerts_on { "on" } else { "off" }, mi.zones.iter().map(|z| z.name.clone()).collect::<Vec<_>>().join(", "), mi.masks.iter().map(|z| z.name.clone()).collect::<Vec<_>>().join(", ")))
            }
            "cameras_admin_form" => {
                if ["password", "pass", "secret", "value"].iter().any(|k| args.has(k)) {
                    return Err("The password is typed by the person in the masked field, never given to a tool.".into());
                }
                if id.is_empty() {
                    self.goto(Page::Cameras);
                    self.add_camera();
                } else {
                    self.pick(&id)?;
                    self.edit_camera();
                }
                if self.form.is_none() {
                    return self.said().and(Err("The form could not be opened.".into()));
                }
                Ok("The form is open on the person's screen; they type the password and press Save.".into())
            }
            "cameras_admin_trust_open" => {
                self.pick(&id)?;
                self.ask_trust();
                if self.ask.is_none() {
                    return self.said().and(Err("No certificate waits for an answer.".into()));
                }
                Ok("The question is open on the person's screen; only their yes trusts the certificate.".into())
            }
            "cameras_admin_export_open" => {
                let c = self.pick(&id)?;
                self.open_page(true);
                if !matches!(self.page, Page::Recording(_)) {
                    return self.said().and(Err(format!("The recordings of {} cannot be opened.", c.name)));
                }
                Ok("The recordings page is open; the person picks a day and the export asks them first.".into())
            }
            "cameras_admin_remove" => {
                self.pick(&id)?;
                // the person has just been asked by the core's card, so the screen's own question is not asked twice
                self.ask_remove();
                if self.ask.is_none() {
                    return self.said().and(Err("That camera cannot be removed.".into()));
                }
                self.run_ask();
                self.said()
            }
            "cameras_admin_access" => {
                let c = self.pick(&id)?;
                if c.kind == Kind::Usb || !c.manage {
                    return Err(format!("Only {} (or an administrator) can change who may watch this camera.", if c.kind == Kind::Usb { "nobody" } else { c.owner.as_str() }));
                }
                let person = args.str("person").unwrap_or("").to_string();
                let allow = args.bool("allow").ok_or("Say allow true or false.")?;
                let mut allowed = c.allowed.clone();
                allowed.retain(|p| p != &person);
                if allow {
                    allowed.push(person.clone());
                }
                let cam = NewCam { name: c.name.clone(), address: c.address.clone(), user: c.user.clone(), allowed };
                let said = self.port.save(Some(&c.id), &cam, None)?;
                self.reload();
                Ok(format!("{said} {person} may {}watch it.", if allow { "" } else { "no longer " }))
            }
            "cameras_admin_listen" => {
                self.pick(&id)?;
                let on = args.bool("on").ok_or("Say on true or false.")?;
                if on != self.listening.is_some() {
                    self.toggle_listen();
                }
                self.said()
            }
            "cameras_admin_recording" => {
                let c = self.pick(&id)?;
                let mode = match args.str("mode").unwrap_or("") {
                    "off" => RecMode::Off,
                    "continuous" => RecMode::Continuous,
                    "schedule" => RecMode::Schedule,
                    _ => return Err("The mode is off, continuous or schedule.".into()),
                };
                self.port.rec_set(&c.id, &RecChange { mode: Some(mode), ..RecChange::default() })?;
                Ok(format!("{} is now recorded: {}.", c.name, args.str("mode").unwrap_or("")))
            }
            "cameras_admin_shape_points" => {
                let c = self.pick(&id)?;
                let mask = match args.str("kind").unwrap_or("") {
                    "zone" => false,
                    "mask" => true,
                    _ => return Err("The kind is zone or mask.".into()),
                };
                let name = args.str("name").ok_or("which shape?")?.to_string();
                let mut pts = Vec::new();
                for part in args.str("points").unwrap_or("").split(';').filter(|p| !p.trim().is_empty()) {
                    let (x, y) = part.split_once(',').ok_or("Write the points as x,y;x,y;x,y.")?;
                    pts.push((x.trim().parse::<f32>().map_err(|_| "A point is two numbers from 0 to 1.")?, y.trim().parse::<f32>().map_err(|_| "A point is two numbers from 0 to 1.")?));
                }
                self.port.motion_shape_replace(&c.id, mask, &name, &pts)?;
                self.reload();
                Ok(format!("Moved the corners of {name} on {}.", c.name))
            }
            "cameras_admin_watching" => {
                let c = self.pick(&id)?;
                let mode = match args.str("mode").unwrap_or("") {
                    "off" => MotionMode::Off,
                    "watched" => MotionMode::Watched,
                    "always" => MotionMode::Always,
                    _ => return Err("The mode is off, watched or always.".into()),
                };
                self.port.motion_set(&c.id, &MotionChange { mode: Some(mode), ..MotionChange::default() })?;
                Ok(format!("{} is now watched for motion: {}.", c.name, args.str("mode").unwrap_or("")))
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

/// The motion info type, named for the closures above.
pub type Info = iyakki_ui_sdk::camadmin::MotionInfo;

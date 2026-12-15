//! Settings -> Bluetooth: the page, drawn.
//!
//! The page itself (the state machine, the rows to choose, the keys, the scan and pairing popups, the log lines) is the library's
//! `BluetoothPane` (`iyakki-settings-devices`, `bt::pane`) over the `BtPort` trait; this file is what stays with the toolkit: the drawing of
//! the pane's state with `Gfx`, and [`BtPage`], the thin wrapper every old caller still uses. `BtPage::new` makes the pane over the real port
//! (`settings_adapters/bluetooth.rs`: the hardware library's `Control` and roots from a [`DeviceEnv`]). Every method of the pane is reached
//! through `Deref`, so the classic Settings, its tests and the shell compile unchanged.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use crate::access::{self, Meta, Role, State};
use crate::btmodel::{Fix, Icon, NearbyRow, PairState, PairedRow, RowAct, ScanView, Switch, Tone, NEARBY_SHOWN};
use crate::fx;
use crate::gfx::{Face, Gfx};
use crate::safeclamp::SafeClamp;
use crate::ui::{Event, Key, ACCENT_MAIN as ACCENT, DIM, MUTED, OK, R, TEXT};

use iyakki_settings_devices::bt::pane::{state_name, Focus, MAX_ROW_CODE, PASSKEY_LEN, PIN_MAX, SEARCH_ID, SUB_ADV, SUB_ADVANCED, SUB_AGAIN, SUB_AUDIO, SUB_DRIVER, SUB_FIRMWARE, SUB_MORE, SUB_SCAN, SUB_SWITCH};
pub use iyakki_settings_devices::bt::pane::dialog_words;
pub use iyakki_settings_devices::bt::BluetoothPane;

use super::devices::DeviceEnv;
use super::settings_adapters::bluetooth::BtAdapter;

const WARN: [u8; 4] = iyakki_uikit::ui::AMBER;

enum Block {
    Switch,
    Heading(&'static str),
    NoPaired,
    Paired(usize),
    AudioCard,
    Scan,
    AdvancedToggle,
    Advanced,
}

/// The Bluetooth page: the library pane, drawn here.
pub struct BtPage(BluetoothPane);

impl Deref for BtPage {
    type Target = BluetoothPane;
    fn deref(&self) -> &BluetoothPane {
        &self.0
    }
}

impl DerefMut for BtPage {
    fn deref_mut(&mut self) -> &mut BluetoothPane {
        &mut self.0
    }
}

impl BtPage {
    pub fn new(env: DeviceEnv) -> BtPage {
        BtPage(BluetoothPane::new(Arc::new(BtAdapter::new(env.ctl, env.roots))))
    }

    pub fn replace_machine(&mut self, env: DeviceEnv) {
        *self = BtPage::new(env);
    }

    /// The page, inside `a` (below the title and above nothing: the status line is at its top).
    pub fn render(&mut self, g: &mut Gfx, a: R, s: f32) {
        render(&mut self.0, g, a, s)
    }

    /// The popup (and the forget card), drawn last over everything.
    pub fn render_dialogs(&mut self, g: &mut Gfx, area: R, s: f32) {
        render_dialogs(&mut self.0, g, area, s)
    }
}

// ---------------------------------------------------------------------------------------------------- drawing

// ---------------------------------------------------------------------------------------------- drawing

/// The page, inside `a` (below the title and above nothing: the status line is at its top).
pub fn render(pane: &mut BluetoothPane, g: &mut Gfx, a: R, s: f32) {
    let list = pane.clamp_sel();
    // the status line has one fixed place: the top of the page
    match &pane.status {
        Some((m, ok, _)) => {
            fx::status_line(g, a.x, a.y, a.w, s, m, *ok);
        }
        None => {}
    }
    let top = a.y + 26.0 * s;
    let avail = (a.y + a.h - top).max(0.0);
    let cw = a.w - 14.0 * s;
    let blocks = blocks(pane, g, cw, s);
    let sel_block = blocks.iter().position(|(b, _)| block_focus(pane, b, &list) == Some(pane.sel)).unwrap_or(0);
    pane.first = pane.first.min(blocks.len().saturating_sub(1));
    if sel_block < pane.first {
        pane.first = sel_block;
    }
    // advance the first block until the chosen one fits
    loop {
        let used: f32 = blocks[pane.first..=sel_block.max(pane.first)].iter().map(|b| b.1 + 8.0 * s).sum();
        if used <= avail || pane.first >= sel_block {
            break;
        }
        pane.first += 1;
    }
    let mut y = top;
    for (idx, (b, h)) in blocks.iter().enumerate().skip(pane.first) {
        let h = *h;
        if y + h > a.y + a.h + 0.5 {
            if idx == pane.first {
                // a block taller than the page: draw it anyway from the top (nothing else would be reachable)
            } else {
                break;
            }
        }
        let h = &h;
        // a heading with nothing under it is not drawn at the bottom
        if matches!(b, Block::Heading(_)) && blocks.get(idx + 1).is_some_and(|n| y + h + 8.0 * s + n.1 > a.y + a.h + 0.5) {
            break;
        }
        let r = R::new(a.x, y, cw, *h);
        draw_block(pane, g, b, r, s, &list);
        y += h + 8.0 * s;
    }
    let first = pane.first;
    let visible = blocks.iter().enumerate().skip(first).scan(top, |y, (_, (_, h))| {
        let at = *y;
        *y += h + 8.0 * s;
        Some(at + h <= a.y + a.h + 0.5)
    }).filter(|v| *v).count();
    fx::scrollbar(g, R::new(a.x + a.w - 6.0 * s, top, 6.0 * s, avail), s, first, visible.max(1), blocks.len(), ACCENT);
}

/// The popup (and the forget card), drawn last over everything.
pub fn render_dialogs(pane: &mut BluetoothPane, g: &mut Gfx, area: R, s: f32) {
    if let Some((_, name)) = &pane.forget {
        let text = format!("Forget {name}? It must be paired again to be used.");
        super::widgets::render_confirm(g, area, s, &text, "Yes, forget it");
        return;
    }
    let Some(d) = &pane.dialog else { return render_popup(pane, g, area, s) };
    let state = pane.model.pair.clone();
    let ours = d.ours;
    let name = state_name(&state).unwrap_or(&d.name).to_string();
    let title = format!("Pair with {name}");
    let (digits, lines, buttons): (Option<String>, Vec<String>, Vec<(String, [u8; 4], Event)>) = match &state {
        PairState::Idle | PairState::Running(_) => (None, vec!["Connecting ...".into(), "Put the device in pairing mode if it does not answer.".into()], vec![("Cancel".into(), MUTED, Event::Key(Key::Esc))]),
        PairState::Confirm(_, v) => (
            Some(format!("{:03} {:03}", v / 1000, v % 1000)),
            vec!["Confirm this number on both devices.".into(), "Choose Yes only if it is the same.".into()],
            vec![("Yes".into(), if ours { ACCENT } else { MUTED }, Event::Key(Key::Char('y'))), ("No".into(), if ours { MUTED } else { ACCENT }, Event::Key(Key::Char('n')))],
        ),
        PairState::ConfirmNoNumber(_) => (
            None,
            vec![format!("Accept pairing with {name}?"), "It will not send audio or files. Say Yes only if you started this just now.".into()],
            vec![("Yes".into(), if ours { ACCENT } else { MUTED }, Event::Key(Key::Char('y'))), ("No".into(), if ours { MUTED } else { ACCENT }, Event::Key(Key::Char('n')))],
        ),
        PairState::ShowPasskey(_, k) => (Some(format!("{:03} {:03}", k / 1000, k % 1000)), vec![format!("Type this passkey on {name}, then press Enter there.")], vec![("Cancel".into(), ACCENT, Event::Key(Key::Esc))]),
        PairState::ShowPin(_, p) => (Some(p.clone()), vec![format!("Type this PIN on {name}, then press Enter there.")], vec![("Cancel".into(), ACCENT, Event::Key(Key::Esc))]),
        PairState::TypePasskey(_) => (
            None,
            vec![format!("Type the passkey shown on {name}."), "Then choose OK or press Enter.".into()],
            vec![("OK".into(), ACCENT, Event::Key(Key::Enter)), ("Cancel".into(), MUTED, Event::Key(Key::Esc))],
        ),
        PairState::TypePin(_, hint) => {
            let mut l = vec![format!("Type the PIN shown on {name} (1 to 16 characters).")];
            let mut b = vec![("OK".into(), ACCENT, Event::Key(Key::Enter)), ("Cancel".into(), MUTED, Event::Key(Key::Esc))];
            if *hint {
                l.push(format!("If {name} shows no PIN, many use 0000 or 1234."));
                b.push(("Use 0000".into(), MUTED, Event::Paste("0000".into())));
                b.push(("Use 1234".into(), MUTED, Event::Paste("1234".into())));
            }
            (None, l, b)
        }
        PairState::Done(Ok(_)) => (None, vec!["Paired.".into(), "Connect now?".into()], vec![("Connect now".into(), ACCENT, Event::Key(Key::Enter)), ("Not now".into(), MUTED, Event::Key(Key::Esc))]),
        PairState::Done(Err(e)) => (None, vec!["Pairing did not work.".into(), e.clone()], vec![("Try again".into(), ACCENT, Event::Key(Key::Enter)), ("Close".into(), MUTED, Event::Key(Key::Esc))]),
    };
    let pw = (500.0 * s).min(area.w - 24.0 * s);
    let text_w = pw - 52.0 * s;
    let mut wrapped: Vec<String> = Vec::new();
    for l in &lines {
        wrapped.extend(g.wrap(15.0 * s, l, Face::Sans, text_w));
    }
    let size = 14.0 * s;
    let mut rows = 1usize;
    let mut bx = 0.0f32;
    for (l, _, _) in &buttons {
        let bw = g.text_width(size, l, Face::Bold) + size * 1.7;
        if bx > 0.0 && bx + bw > text_w {
            rows += 1;
            bx = 0.0;
        }
        bx += bw + 10.0 * s;
    }
    let typing = match &state {
        PairState::TypePasskey(_) => Some(true),
        PairState::TypePin(..) => Some(false),
        _ => None,
    };
    let msg_lines: Vec<String> = match (typing, d.msg.is_empty()) {
        (Some(_), false) => g.wrap(14.0 * s, &d.msg, Face::Sans, text_w),
        _ => vec![],
    };
    // the passkey is six boxes, the PIN one box; both sized to fit the popup at any text size
    let box_w = ((text_w - 5.0 * 6.0 * s) / PASSKEY_LEN as f32).clamp_safe(10.0, 46.0 * s);
    let entry_h = match typing {
        Some(true) => (box_w * 1.3).max(30.0 * s).min(60.0 * s) + 12.0 * s,
        Some(false) => 52.0 * s + 12.0 * s,
        None => 0.0,
    };
    let digits_h = (if digits.is_some() { 74.0 * s } else { 0.0 }) + entry_h + msg_lines.len() as f32 * 19.0 * s;
    let ph = 56.0 * s + digits_h + wrapped.len() as f32 * 21.0 * s + 14.0 * s + rows as f32 * (size * 2.1 + 10.0 * s) + 20.0 * s;
    let p = fx::modal(g, area, s, pw, ph, ACCENT, false);
    let mut y = fx::modal_title(g, p, s, &title, ACCENT) + 4.0 * s;
    if let Some(dg) = &digits {
        let ds = 52.0 * s;
        let w = g.text_width(ds, dg, Face::Mono);
        g.text(p.x + (p.w - w) / 2.0, y, ds, TEXT, dg, Face::Mono);
        g.hit(R::new(p.x + 20.0 * s, y, p.w - 40.0 * s, 66.0 * s), Event::Tick, &format!("Number: {}", dg.replace(' ', " ")));
        y += digits_h;
    }
    for l in &wrapped {
        g.text(p.x + 26.0 * s, y, 15.0 * s, TEXT, l, Face::Sans);
        y += 21.0 * s;
    }
    if let Some(passkey) = typing {
        y = draw_entry(g, p.x + 26.0 * s, y + 4.0 * s, text_w, s, passkey, &d.entry, box_w, (pane.ticks / 15) % 2 == 0);
        for l in &msg_lines {
            g.text(p.x + 26.0 * s, y, 14.0 * s, WARN, l, Face::Sans);
            y += 19.0 * s;
        }
    }
    y += 14.0 * s;
    g.button_flow(p.x + 26.0 * s, y, text_w, size, 10.0 * s, &buttons);
}

/// The scan popup: the frame of the Wi-Fi list, "Scanning..." or the problem, a short list of devices (scrolls), the buttons.
fn render_popup(pane: &mut BluetoothPane, g: &mut Gfx, area: R, s: f32) {
    if pane.popup.is_none() {
        return;
    }
    let running = match pane.model.scanning() {
        ScanView::Running(secs) => Some(secs),
        ScanView::Idle => None,
    };
    let err = pane.model.scan_error().map(|e| e.to_string());
    let n = pane.model.nearby(&pane.search.value, pane.all);
    let rows = n.rows.clone();
    let pw = (520.0 * s).min(area.w - 40.0 * s);
    let text_w = pw - 52.0 * s;
    let msg = pane.popup.as_ref().map(|p| p.msg.clone()).unwrap_or_default();
    // the words under the title
    let (info, info_col): (String, [u8; 4]) = match (&running, &err) {
        (Some(secs), _) if rows.is_empty() => (format!("Scanning... {secs} s. Keyboards, mice, game pads and phones appear here."), TEXT),
        (Some(secs), _) => (format!("Scanning... {secs} s"), TEXT),
        (None, Some(e)) => (format!("The scan did not work. {e}"), WARN),
        (None, None) if !pane.search.value.is_empty() && rows.is_empty() => ("No device matches the search.".to_string(), MUTED),
        (None, None) if n.total == 0 => ("No other device was found. Put the device in pairing mode and scan again.".to_string(), MUTED),
        // devices were found but none shows: they have no name and are not a keyboard, mouse, game pad or phone
        (None, None) if rows.is_empty() && n.more > 0 => (format!("Scan finished: {} device{} found, but none has a name or looks like a keyboard, mouse, game pad or phone. Show them, or put your device in pairing mode and scan again.", n.total, if n.total == 1 { "" } else { "s" }), MUTED),
        (None, None) => (format!("Scan finished: {} device{} found. Choose Pair next to the one you want.", n.total, if n.total == 1 { "" } else { "s" }), MUTED),
    };
    let mut info_lines: Vec<String> = g.wrap(14.0 * s, &info, Face::Sans, text_w).into_iter().take(4).collect();
    if !msg.is_empty() {
        info_lines.extend(g.wrap(13.0 * s, &msg, Face::Sans, text_w).into_iter().take(3));
    }
    let msg_from = info_lines.len() - if msg.is_empty() { 0 } else { g.wrap(13.0 * s, &msg, Face::Sans, text_w).len().min(3) };
    // the buttons
    let more_label = if pane.all { "Show fewer devices".to_string() } else { format!("Show {} more device{}", n.more, if n.more == 1 { "" } else { "s" }) };
    let mut buttons: Vec<(String, [u8; 4], Event)> = Vec::new();
    let mut again_at = None;
    if running.is_some() {
        buttons.push(("Stop".into(), MUTED, Event::Sub(SUB_SCAN, Key::Enter)));
    } else {
        again_at = Some(buttons.len());
        buttons.push((if err.is_some() { "Try again" } else { "Scan again" }.into(), ACCENT, Event::Sub(SUB_AGAIN, Key::Enter)));
        if pane.search.value.is_empty() && (n.more > 0 || (pane.all && n.total > NEARBY_SHOWN)) {
            buttons.push((more_label, MUTED, Event::Sub(SUB_MORE, Key::Enter)));
        }
    }
    buttons.push(("Close".into(), MUTED, Event::Key(Key::Esc)));
    let bsize = 14.0 * s;
    let bh = bsize * 2.1;
    let brows = flow_rows(g, text_w, bsize, 10.0 * s, &buttons.iter().map(|b| b.0.as_str()).collect::<Vec<_>>());
    let search_h = if pane.all || n.total > NEARBY_SHOWN { 44.0 * s } else { 0.0 };
    let rowh = 58.0 * s;
    let fixed = 56.0 * s + info_lines.len() as f32 * 19.0 * s + 8.0 * s + search_h + 12.0 * s + brows as f32 * (bh + 10.0 * s) + 20.0 * s;
    let room = (area.h - 16.0 * s - fixed).max(0.0);
    let fit = if rows.is_empty() { 0 } else { ((room / rowh).floor() as usize).clamp(1, 5).min(rows.len()) };
    let ph = fixed + fit as f32 * rowh;
    let p = fx::modal(g, area, s, pw, ph, ACCENT, false);
    let mut y = fx::modal_title(g, p, s, "Scan for devices", ACCENT) + 2.0 * s;
    if running.is_some() {
        let pulse = ((pane.ticks / 6) % 3) as f32;
        for k in 0..3 {
            g.circle(p.x + p.w - 30.0 * s + k as f32 * 8.0 * s - 12.0 * s, p.y + 30.0 * s, 2.0 * s + if k as f32 == pulse { 2.0 * s } else { 0.0 }, ACCENT);
        }
    }
    for (i, l) in info_lines.iter().enumerate() {
        let (size, col) = if i >= msg_from { (13.0 * s, WARN) } else { (14.0 * s, info_col) };
        g.text(p.x + 26.0 * s, y, size, col, l, Face::Sans);
        y += 19.0 * s;
    }
    y += 8.0 * s;
    if search_h > 0.0 {
        let focused = pane.search_focus;
        pane.search.render(g, R::new(p.x + 26.0 * s, y, text_w, 36.0 * s), focused, s, (pane.ticks / 15) % 2 == 0, Face::Sans, SEARCH_ID);
        y += search_h;
    }
    // keep the chosen row inside the window
    let sel = pane.popup.as_ref().map(|p| p.sel).unwrap_or(0);
    let mut first = pane.popup.as_ref().map(|p| p.first).unwrap_or(0);
    if fit > 0 {
        if sel < rows.len() {
            if sel < first {
                first = sel;
            } else if sel >= first + fit {
                first = sel + 1 - fit;
            }
        }
        first = first.min(rows.len().saturating_sub(fit));
    } else {
        first = 0;
    }
    if let Some(pp) = pane.popup.as_mut() {
        pp.first = first;
        pp.fit = fit.max(1);
    }
    for (k, row) in rows.iter().enumerate().skip(first).take(fit) {
        let rr = R::new(p.x + 20.0 * s, y + (k - first) as f32 * rowh, p.w - 40.0 * s - if rows.len() > fit { 10.0 * s } else { 0.0 }, rowh - 4.0 * s);
        draw_nearby(pane, g, rr, s, row, k, k == sel);
        if k == sel {
            access::report_focus(access::Node::new(&format!("{}, {}", row.name, if row.pairable { "pair" } else { "not supported" }), Role::Button, State::default()));
        }
    }
    if rows.len() > fit && fit > 0 {
        fx::scrollbar(g, R::new(p.x + p.w - 28.0 * s, y, 8.0 * s, fit as f32 * rowh), s, first, fit, rows.len(), ACCENT);
    }
    y += fit as f32 * rowh + 12.0 * s;
    // the buttons, one flow; the chosen one gets a ring
    let (mut bx, mut by) = (p.x + 26.0 * s, y);
    let x0 = bx;
    for (i, (label, acc, ev)) in buttons.iter().enumerate() {
        let bw = g.text_width(bsize, label, Face::Bold) + bsize * 1.7;
        if bx > x0 && bx + bw > x0 + text_w {
            bx = x0;
            by += bh + 10.0 * s;
        }
        g.button(bx, by, bsize, label, *acc, ev.clone());
        if again_at == Some(i) && sel == rows.len() {
            g.rrect_outline(bx - 3.0 * s, by - 3.0 * s, bw + 6.0 * s, bh + 6.0 * s, (bh + 6.0 * s) / 2.0, 2.0 * s, TEXT);
            access::report_focus(access::Node::new(label, Role::Button, State::default()));
        }
        bx += bw + 10.0 * s;
    }
}

fn blocks(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32) -> Vec<(Block, f32)> {
    let mut v = Vec::new();
    v.push((Block::Switch, switch_height(pane, g, w, s)));
    v.push((Block::Heading("Paired devices"), 22.0 * s));
    let paired = pane.model.paired_rows();
    if paired.is_empty() {
        v.push((Block::NoPaired, 44.0 * s));
    }
    for (i, r) in paired.iter().enumerate() {
        v.push((Block::Paired(i), paired_height(pane, g, w, s, r)));
    }
    if pane.model.view.switch == Switch::On && pane.model.audio.ready {
        v.push((Block::AudioCard, 56.0 * s));
    }
    v.push((Block::Heading("Nearby devices"), 22.0 * s));
    v.push((Block::Scan, scan_height(pane, g, w, s)));
    v.push((Block::AdvancedToggle, 46.0 * s));
    if pane.advanced {
        v.push((Block::Advanced, advanced_height(pane, g, w, s)));
    }
    v
}

/// The focus index a block stands for.
fn block_focus(pane: &BluetoothPane, b: &Block, list: &[Focus]) -> Option<usize> {
    let paired = pane.model.paired_rows();
    let _ = paired;
    match b {
        Block::Switch => Some(0),
        Block::Paired(i) => Some(1 + i),
        Block::Scan => list.iter().position(|f| *f == Focus::Scan),
        Block::AdvancedToggle => list.iter().position(|f| *f == Focus::Advanced),
        _ => None,
    }
}

fn switch_lines(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32) -> Vec<String> {
    let why = pane.model.view.why_text();
    if why.is_empty() {
        return Vec::new();
    }
    g.wrap(13.0 * s, &why, Face::Sans, w - 36.0 * s).into_iter().take(4).collect()
}

fn fix_labels(pane: &BluetoothPane) -> Vec<(String, [u8; 4], Event)> {
    pane.model
        .view
        .fixes()
        .into_iter()
        .map(|f| match f {
            Fix::Firmware => ("Install firmware".to_string(), ACCENT, Event::Sub(SUB_FIRMWARE, Key::Enter)),
            Fix::LoadDriver => ("Load the driver anyway".to_string(), MUTED, Event::Sub(SUB_DRIVER, Key::Enter)),
        })
        .collect()
}

fn switch_height(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32) -> f32 {
    let mut h = 70.0 * s;
    if pane.model.view.headline.is_some() {
        h += 20.0 * s;
    }
    h += switch_lines(pane, g, w, s).len() as f32 * 17.0 * s;
    let fixes = fix_labels(pane);
    if !fixes.is_empty() {
        let rows = flow_rows(g, w - 36.0 * s, 14.0 * s, 10.0 * s, &fixes.iter().map(|f| f.0.as_str()).collect::<Vec<_>>());
        h += 8.0 * s + rows as f32 * (14.0 * s * 2.1 + 10.0 * s);
    }
    h + 8.0 * s
}

fn paired_inline(_pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32, r: &PairedRow) -> bool {
    let labels: Vec<&str> = r.buttons.iter().map(|b| b.1.as_str()).collect();
    let bw = buttons_width(g, 13.0 * s, &labels, 8.0 * s);
    w - 66.0 * s - bw - 20.0 * s >= 190.0 * s
}

fn paired_height(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32, r: &PairedRow) -> f32 {
    if paired_inline(pane, g, w, s, r) {
        64.0 * s
    } else {
        let labels: Vec<&str> = r.buttons.iter().map(|b| b.1.as_str()).collect();
        let rows = flow_rows(g, w - 66.0 * s - 12.0 * s, 13.0 * s, 8.0 * s, &labels);
        64.0 * s + rows as f32 * (13.0 * s * 2.1 + 8.0 * s) + 4.0 * s
    }
}

fn scan_height(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32) -> f32 {
    let tw = scan_text_w(pane, g, w, s);
    let lines = g.wrap(13.0 * s, &scan_text(pane), Face::Sans, tw).len().min(3) as f32;
    (lines * 17.0 * s + 22.0 * s).max(56.0 * s)
}

fn scan_text(pane: &BluetoothPane) -> String {
    if pane.model.view.switch == Switch::On {
        "Look for keyboards, mice, game pads and phones to pair. The list opens in a popup.".to_string()
    } else {
        "Turn Bluetooth on to look for devices.".to_string()
    }
}

fn scan_text_w(pane: &BluetoothPane, g: &mut Gfx, w: f32, s: f32) -> f32 {
    let bw = if pane.model.view.switch == Switch::On { g.text_width(14.0 * s, "Scan", Face::Bold) + 14.0 * s * 1.7 } else { 0.0 };
    (w - 36.0 * s - bw - 12.0 * s).max(60.0)
}

fn advanced_height(pane: &BluetoothPane, _g: &mut Gfx, _w: f32, s: f32) -> f32 {
    let mut n = 3.0;
    if pane.model.view.state.held {
        n += 1.0;
    }
    n * 50.0 * s + 8.0 * s
}

fn draw_block(pane: &mut BluetoothPane, g: &mut Gfx, b: &Block, r: R, s: f32, list: &[Focus]) {
    match b {
        Block::Switch => draw_switch(pane, g, r, s, list),
        Block::Heading(t) => {
            fx::section_title(g, r.x, r.y, r.w, s, t, fx::CYAN);
        }
        Block::NoPaired => {
            let t = if pane.model.view.switch == Switch::On { "Nothing is paired yet. Put a keyboard, mouse or phone in pairing mode and choose Scan, then Pair next to it." } else { "Nothing is paired yet." };
            for (i, l) in g.wrap(13.0 * s, t, Face::Sans, r.w - 8.0 * s).into_iter().take(2).enumerate() {
                g.text(r.x + 4.0 * s, r.y + 4.0 * s + i as f32 * 17.0 * s, 13.0 * s, DIM, &l, Face::Sans);
            }
        }
        Block::Paired(i) => {
            let rows = pane.model.paired_rows();
            if let Some(row) = rows.get(*i) {
                draw_paired(pane, g, r, s, row, 1 + i);
            }
        }
        Block::AudioCard => draw_audio(pane, g, r, s),
        Block::Scan => draw_scan(pane, g, r, s, list),
        Block::AdvancedToggle => {
            let fi = list.iter().position(|f| *f == Focus::Advanced).unwrap_or(0);
            let t = if pane.advanced { "Advanced (open)" } else { "Advanced" };
            draw_simple_row(pane, g, r, s, t, "The radio and the controller separately, the driver, look again.", fi, Event::Sub(SUB_ADVANCED, Key::Enter));
            access::describe(t, &Event::Sub(SUB_ADVANCED, Key::Enter), Meta::new(Role::Button, State::default().expanded(pane.advanced)).named("Advanced"));
        }
        Block::Advanced => draw_advanced(pane, g, r, s),
    }
}

fn draw_simple_row(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32, title: &str, sub: &str, fi: usize, ev: Event) {
    let hot = g.hovered(r);
    fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, fi == pane.sel, hot, ACCENT);
    g.hit(r, ev, title);
    let t = g.fit(15.0 * s, title, Face::Bold, r.w - 36.0 * s);
    g.text(r.x + 18.0 * s, r.y + 6.0 * s, 15.0 * s, TEXT, &t, Face::Bold);
    let sub = g.fit(12.0 * s, sub, Face::Sans, r.w - 36.0 * s);
    g.text(r.x + 18.0 * s, r.y + 26.0 * s, 12.0 * s, DIM, &sub, Face::Sans);
}

fn draw_switch(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32, list: &[Focus]) {
    let sw = pane.model.view.switch;
    let _ = list;
    let hot = g.hovered(r);
    fx::row_at(g, r.x, r.y, r.w, r.h, 14.0 * s, pane.sel == 0, hot, ACCENT);
    g.text(r.x + 18.0 * s, r.y + 12.0 * s, 17.0 * s, TEXT, "Bluetooth", Face::Bold);
    let col = match sw {
        Switch::On => OK,
        Switch::Off => DIM,
        _ => WARN,
    };
    g.text(r.x + 18.0 * s, r.y + 38.0 * s, 15.0 * s, col, sw.words(), Face::Bold);
    let (swr_w, swr_h) = (56.0 * s, 30.0 * s);
    let sr = R::new(r.x + r.w - 18.0 * s - swr_w, r.y + 20.0 * s, swr_w, swr_h);
    let on = sw == Switch::On;
    fx::switch(g, sr, on, sw.can_toggle(), ACCENT, s);
    // the whole top of the card is the switch (a fix button below has its own region)
    let top = R::new(r.x, r.y, r.w, 68.0 * s);
    g.hit(top, Event::Sub(SUB_SWITCH, Key::Enter), "Bluetooth switch");
    access::describe("Bluetooth switch", &Event::Sub(SUB_SWITCH, Key::Enter), Meta::new(Role::Toggle, State::default().checked(on).disabled(!sw.can_toggle()).value(sw.words())).named("Bluetooth switch"));
    let mut y = r.y + 66.0 * s;
    if let Some(h) = &pane.model.view.headline {
        let t = g.fit(12.0 * s, h, Face::Sans, r.w - 36.0 * s);
        g.text(r.x + 18.0 * s, y, 12.0 * s, MUTED, &t, Face::Sans);
        y += 20.0 * s;
    }
    for l in switch_lines(pane, g, r.w, s) {
        g.text(r.x + 18.0 * s, y, 13.0 * s, DIM, &l, Face::Sans);
        y += 17.0 * s;
    }
    let fixes = fix_labels(pane);
    if !fixes.is_empty() {
        g.button_flow(r.x + 18.0 * s, y + 8.0 * s, r.w - 36.0 * s, 14.0 * s, 10.0 * s, &fixes);
    }
}

fn draw_audio(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32) {
    let a = &pane.model.audio;
    let (title, button) = match &a.device {
        Some(d) if d.state == crate::btmodel::AudioState::Playing => (format!("Playing from {}", d.title()), "Disconnect"),
        Some(d) => (format!("{} is connected for audio", d.title()), "Disconnect"),
        None if a.pairing_open => ("Waiting for a phone to pair".to_string(), "Close pairing"),
        None => ("Audio from a phone".to_string(), "Let a phone pair"),
    };
    g.rrect(r.x, r.y, r.w, r.h, 12.0 * s, crate::ui::CARD);
    let size = 13.0 * s;
    let bw = g.text_width(size, button, Face::Bold) + size * 1.7;
    let tw = (r.w - bw - 40.0 * s).max(60.0);
    let t = g.fit(15.0 * s, &title, Face::Bold, tw);
    g.text(r.x + 16.0 * s, r.y + 7.0 * s, 15.0 * s, TEXT, &t, Face::Bold);
    let line = g.fit(12.0 * s, &a.line(), Face::Sans, tw);
    g.text(r.x + 16.0 * s, r.y + 30.0 * s, 12.0 * s, DIM, &line, Face::Sans);
    g.button(r.x + r.w - bw - 12.0 * s, r.y + (r.h - size * 2.1) / 2.0, size, button, ACCENT, Event::Sub(SUB_AUDIO, Key::Enter));
}

/// The page's Scan row: what it does, and the button that opens the scan popup.
fn draw_scan(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32, list: &[Focus]) {
    let can = pane.model.view.switch == Switch::On;
    let fi = list.iter().position(|f| *f == Focus::Scan);
    let hot = g.hovered(r);
    fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, fi == Some(pane.sel), hot, ACCENT);
    let tw = scan_text_w(pane, g, r.w, s);
    for (i, l) in g.wrap(13.0 * s, &scan_text(pane), Face::Sans, tw).into_iter().take(3).enumerate() {
        g.text(r.x + 18.0 * s, r.y + 10.0 * s + i as f32 * 17.0 * s, 13.0 * s, if can { MUTED } else { DIM }, &l, Face::Sans);
    }
    if can {
        g.hit(r, Event::Sub(SUB_SCAN, Key::Enter), "Scan for devices");
        let size = 14.0 * s;
        let bw = g.text_width(size, "Scan", Face::Bold) + size * 1.7;
        g.button_touch(r.x + r.w - bw - 12.0 * s, r.y + (r.h - size * 2.1) / 2.0, size, "Scan", ACCENT, Event::Sub(SUB_SCAN, Key::Enter), 40.0 * s);
    }
}

fn draw_paired(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32, row: &PairedRow, fi: usize) {
    let hot = g.hovered(r);
    fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, fi == pane.sel, hot, ACCENT);
    if fi < MAX_ROW_CODE {
        g.hit(r, Event::Sub(fi as u8, Key::Enter), &format!("{}, {}", row.name, row.chip));
    }
    draw_icon(g, row.icon, r.x + 14.0 * s, r.y + 14.0 * s, 36.0 * s, MUTED);
    let inline = paired_inline(pane, g, r.w, s, row);
    let labels: Vec<&str> = row.buttons.iter().map(|b| b.1.as_str()).collect();
    let bw = buttons_width(g, 13.0 * s, &labels, 8.0 * s);
    let text_w = if inline { r.w - 66.0 * s - bw - 20.0 * s } else { r.w - 66.0 * s - 12.0 * s };
    let tx = r.x + 62.0 * s;
    let chip_w = g.text_width(12.0 * s, row.chip, Face::Bold) + 12.0 * s * 1.4 + 8.0 * s;
    let name = g.fit(16.0 * s, &row.name, Face::Bold, (text_w - chip_w).max(40.0));
    let nw = g.text_width(16.0 * s, &name, Face::Bold);
    g.text(tx, r.y + 8.0 * s, 16.0 * s, TEXT, &name, Face::Bold);
    let col = match row.tone {
        Tone::Good => OK,
        Tone::Quiet => DIM,
        Tone::Warn => WARN,
    };
    fx::chip(g, tx + nw + 8.0 * s, r.y + 7.0 * s, s, row.chip, col, false);
    let det = g.fit(12.0 * s, &row.detail, Face::Sans, text_w);
    g.text(tx, r.y + 34.0 * s, 12.0 * s, MUTED, &det, Face::Sans);
    let items: Vec<(String, [u8; 4], Event)> = row
        .buttons
        .iter()
        .map(|(a, l)| {
            let code = match a {
                RowAct::Connect => 'c',
                RowAct::Tether => 't',
                RowAct::Audio => 'a',
                RowAct::Forget => 'f',
            };
            let acc = if *a == RowAct::Forget { MUTED } else { ACCENT };
            (l.clone(), acc, Event::Sub(fi.min(255) as u8, Key::Char(code)))
        })
        .collect();
    if inline {
        let bh = 13.0 * s * 2.1;
        let mut bx = r.x + r.w - 12.0 * s - bw + 8.0 * s;
        for (l, acc, ev) in &items {
            bx += g.button(bx, r.y + (r.h - bh) / 2.0, 13.0 * s, l, *acc, ev.clone()) + 8.0 * s;
        }
    } else {
        g.button_flow(tx, r.y + 58.0 * s, r.w - 66.0 * s - 12.0 * s, 13.0 * s, 8.0 * s, &items);
    }
}

fn draw_nearby(_pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32, row: &NearbyRow, fi: usize, chosen: bool) {
    let hot = g.hovered(r);
    fx::row_at(g, r.x, r.y, r.w, r.h, 12.0 * s, chosen, hot, ACCENT);
    if fi < MAX_ROW_CODE {
        g.hit(r, Event::Sub(fi as u8, Key::Enter), &format!("{}, {}", row.name, if row.pairable { "pair" } else { "not supported" }));
    }
    draw_icon(g, row.icon, r.x + 12.0 * s, r.y + (r.h - 32.0 * s) / 2.0, 32.0 * s, MUTED);
    let size = 13.0 * s;
    let right_w = if row.pairable { g.text_width(size, "Pair", Face::Bold) + size * 1.7 + 12.0 * s } else { g.text_width(12.0 * s, "Not supported", Face::Bold) + 24.0 * s };
    let tx = r.x + 54.0 * s;
    let tw = (r.w - 54.0 * s - right_w - 8.0 * s).max(60.0);
    let name = g.fit(15.0 * s, &row.name, Face::Bold, tw);
    g.text(tx, r.y + 7.0 * s, 15.0 * s, if row.named { TEXT } else { MUTED }, &name, if row.named { Face::Bold } else { Face::Mono });
    let sub = if row.pairable || row.note.is_empty() { format!("{} · {}", row.icon.word(), row.signal) } else { format!("{} · {}", row.icon.word(), row.note) };
    let sub = g.fit(12.0 * s, &sub, Face::Sans, tw);
    g.text(tx, r.y + 29.0 * s, 12.0 * s, DIM, &sub, Face::Sans);
    if row.pairable {
        let bw = g.text_width(size, "Pair", Face::Bold) + size * 1.7;
        g.button(r.x + r.w - bw - 12.0 * s, r.y + (r.h - size * 2.1) / 2.0, size, "Pair", ACCENT, Event::Sub(fi.min(255) as u8, Key::Enter));
    } else {
        fx::chip(g, r.x + r.w - right_w + 4.0 * s, r.y + (r.h - 12.0 * s * 1.9) / 2.0, s, "Not supported", DIM, false);
    }
}

fn draw_advanced(pane: &mut BluetoothPane, g: &mut Gfx, r: R, s: f32) {
    let v = &pane.model.view;
    let radio = if v.state.switches.is_empty() { "no radio switch on this adapter".to_string() } else if v.state.hard_blocked() { "blocked by the hardware switch".into() } else if v.radio_on { "on".into() } else { "off".into() };
    let ctl = match (v.state.controller(), v.powered) {
        (None, _) => "no controller".to_string(),
        (Some(c), _) if !c.configured => "not set up".into(),
        (_, true) => "powered on".into(),
        _ => "powered off".into(),
    };
    let mut items: Vec<(String, String, String, Event)> = vec![
        ("Radio".into(), format!("The radio switch (the key on the machine, rfkill): {radio}. The Bluetooth switch above sets this and the controller together."), if v.radio_on { "Turn off".into() } else { "Turn on".into() }, Event::Sub(SUB_ADV, Key::Char('r'))),
        ("Controller".into(), format!("The controller's power: {ctl}."), if v.powered { "Power off".into() } else { "Power on".into() }, Event::Sub(SUB_ADV, Key::Char('c'))),
    ];
    if v.state.held {
        items.push(("Driver".into(), "The Bluetooth drivers are set aside until firmware exists.".into(), "Load driver".into(), Event::Sub(SUB_DRIVER, Key::Enter)));
    }
    items.push(("Hardware".into(), "Read the adapter and its state again.".into(), "Look again".into(), Event::Sub(SUB_ADV, Key::Char('l'))));
    let rh = 50.0 * s;
    for (i, (t, d, b, ev)) in items.iter().enumerate() {
        let rr = R::new(r.x + 12.0 * s, r.y + i as f32 * rh, r.w - 12.0 * s, rh - 4.0 * s);
        g.rrect(rr.x, rr.y, rr.w, rr.h, 10.0 * s, crate::ui::CARD);
        let size = 13.0 * s;
        let bw = g.text_width(size, b, Face::Bold) + size * 1.7;
        let tw = (rr.w - bw - 36.0 * s).max(60.0);
        g.text(rr.x + 14.0 * s, rr.y + 5.0 * s, 14.0 * s, TEXT, t, Face::Bold);
        let d = g.fit(11.0 * s, d, Face::Sans, tw);
        g.text(rr.x + 14.0 * s, rr.y + 25.0 * s, 11.0 * s, DIM, &d, Face::Sans);
        g.button(rr.x + rr.w - bw - 10.0 * s, rr.y + (rr.h - size * 2.1) / 2.0, size, b, ACCENT, ev.clone());
    }
}

/// The entry of the passkey (six boxes, the digits visible: the number is on the other device's screen too) or the PIN (one box). Registers
/// one field for the screen reader: name and count, never what was typed. Returns the y below it.
#[allow(clippy::too_many_arguments)]
fn draw_entry(g: &mut Gfx, x: f32, y: f32, w: f32, s: f32, passkey: bool, entry: &str, box_w: f32, blink: bool) -> f32 {
    let typed: Vec<char> = entry.chars().collect();
    let (label, count, h) = if passkey {
        ("Passkey", format!("{} of {PASSKEY_LEN} digits", typed.len()), (box_w * 1.3).max(30.0 * s).min(60.0 * s))
    } else {
        ("PIN", format!("{} of up to {PIN_MAX} characters", typed.len()), 52.0 * s)
    };
    let field = R::new(x, y, if passkey { 6.0 * box_w + 5.0 * 6.0 * s } else { w }, h);
    if passkey {
        for i in 0..PASSKEY_LEN {
            let bx = x + i as f32 * (box_w + 6.0 * s);
            let here = i == typed.len().min(PASSKEY_LEN - 1);
            g.rrect(bx, y, box_w, h, 8.0 * s, crate::ui::FIELD);
            g.rrect_outline(bx, y, box_w, h, 8.0 * s, if here { 2.0 * s } else { 1.0 * s }, if here { ACCENT } else { DIM });
            let ds = (h * 0.62).min(box_w * 1.1);
            if let Some(c) = typed.get(i) {
                let t = c.to_string();
                let tw = g.text_width(ds, &t, Face::Mono);
                g.text(bx + (box_w - tw) / 2.0, y + (h - g.line_height(ds, Face::Mono)) / 2.0, ds, TEXT, &t, Face::Mono);
            } else if here && blink {
                g.rect(bx + box_w / 2.0 - 1.0 * s, y + h * 0.22, 2.0 * s, h * 0.56, ACCENT);
            }
        }
    } else {
        g.rrect(x, y, w, h, 10.0 * s, crate::ui::FIELD);
        g.rrect_outline(x, y, w, h, 10.0 * s, 2.0 * s, ACCENT);
        let ds = 30.0 * s;
        let shown: String = typed.iter().collect();
        let shown = g.fit(ds, &shown, Face::Mono, w - 28.0 * s);
        let ty = y + (h - g.line_height(ds, Face::Mono)) / 2.0;
        g.text(x + 14.0 * s, ty, ds, TEXT, &shown, Face::Mono);
        if blink {
            let cw = g.text_width(ds, &shown, Face::Mono);
            g.rect(x + 16.0 * s + cw, y + h * 0.2, 2.0 * s, h * 0.6, ACCENT);
        }
    }
    g.hit(field, Event::Tick, label);
    let node_state = State::default().value(count);
    access::describe(label, &Event::Tick, Meta::new(Role::Field, node_state.clone()).named(label));
    access::report_focus(access::Node::new(label, Role::Field, node_state));
    y + h + 12.0 * s
}

fn buttons_width(g: &mut Gfx, size: f32, labels: &[&str], gap: f32) -> f32 {
    labels.iter().map(|l| g.text_width(size, l, Face::Bold) + size * 1.7 + gap).sum::<f32>()
}

fn flow_rows(g: &mut Gfx, w: f32, size: f32, gap: f32, labels: &[&str]) -> usize {
    let (mut rows, mut x) = (1usize, 0.0f32);
    for l in labels {
        let bw = g.text_width(size, l, Face::Bold) + size * 1.7;
        if x > 0.0 && x + bw > w {
            rows += 1;
            x = 0.0;
        }
        x += bw + gap;
    }
    rows
}

/// A small picture of the kind of device, drawn with strokes (no font, no image).
fn draw_icon(g: &mut Gfx, icon: Icon, x: f32, y: f32, size: f32, col: [u8; 4]) {
    let u = size / 36.0;
    g.rrect(x, y, size, size, 8.0 * u, crate::ui::CARD_HOVER);
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    match icon {
        Icon::Keyboard => {
            g.rrect_outline(x + 5.0 * u, cy - 7.0 * u, 26.0 * u, 14.0 * u, 3.0 * u, 1.6 * u, col);
            for row in 0..2 {
                for k in 0..4 {
                    g.rect(x + 9.0 * u + k as f32 * 5.5 * u, cy - 4.0 * u + row as f32 * 5.0 * u, 3.0 * u, 2.0 * u, col);
                }
            }
        }
        Icon::Mouse => {
            g.rrect_outline(cx - 7.0 * u, cy - 11.0 * u, 14.0 * u, 22.0 * u, 7.0 * u, 1.6 * u, col);
            g.line(cx, cy - 11.0 * u, cx, cy - 3.0 * u, 1.4 * u, col);
        }
        Icon::GamePad => {
            g.rrect_outline(x + 5.0 * u, cy - 7.0 * u, 26.0 * u, 15.0 * u, 7.0 * u, 1.6 * u, col);
            g.line(x + 11.0 * u, cy - 2.0 * u, x + 11.0 * u, cy + 4.0 * u, 1.6 * u, col);
            g.line(x + 8.0 * u, cy + 1.0 * u, x + 14.0 * u, cy + 1.0 * u, 1.6 * u, col);
            g.circle(x + 25.0 * u, cy - 1.0 * u, 1.8 * u, col);
            g.circle(x + 21.0 * u, cy + 3.0 * u, 1.8 * u, col);
        }
        Icon::Phone => {
            g.rrect_outline(cx - 7.0 * u, cy - 12.0 * u, 14.0 * u, 24.0 * u, 3.0 * u, 1.6 * u, col);
            g.rect(cx - 3.0 * u, cy + 8.0 * u, 6.0 * u, 1.5 * u, col);
        }
        Icon::Headphones => {
            g.rrect_outline(cx - 10.0 * u, cy - 11.0 * u, 20.0 * u, 18.0 * u, 9.0 * u, 1.8 * u, col);
            g.rrect(cx - 12.0 * u, cy - 1.0 * u, 6.0 * u, 11.0 * u, 2.5 * u, col);
            g.rrect(cx + 6.0 * u, cy - 1.0 * u, 6.0 * u, 11.0 * u, 2.5 * u, col);
        }
        Icon::Other => {
            g.circle(cx, cy, 9.0 * u, col);
            g.circle(cx, cy, 6.5 * u, crate::ui::CARD_HOVER);
            g.circle(cx, cy, 2.0 * u, col);
        }
    }
}

#[cfg(test)]
mod entry_tests {
    use iyakki_settings_devices::bt::pane::Dialog;

    #[test]
    fn the_typed_number_is_overwritten_and_emptied_by_wipe() {
        let mut d = Dialog::new("Pixel".into(), true);
        d.entry.push_str("123456");
        d.wipe();
        assert!(d.entry.is_empty());
    }
}

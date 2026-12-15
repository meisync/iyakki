//! Which part of the framebuffer the monitor really shows (moved from `iyakki-chatrun` `display.rs`, F-SDK-1381): the pure rules over the
//! connectors the core's screen facts give. Below the shell and the apps so the framebuffer (`fb.rs`) and the boot screen draw through it.
//! `iyakki-chatrun::display` re-exports these names, so no caller changed. To remove: move the items back and delete this file.

use iyakki_core_api::screenfacts::Connector;

/// The size to lay the shell out for, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visible {
    pub width: u32,
    pub height: u32,
    /// "eDP-1 preferred mode", or what made the buffer size the answer.
    pub source: String,
}

impl Visible {
    /// True when the monitor shows less than the whole buffer.
    pub fn smaller_than(&self, buffer: (u32, u32)) -> bool {
        (self.width, self.height) != buffer
    }
}

/// A built-in panel: the one that is "the" screen when several are connected.
fn is_internal(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("edp") || n.contains("lvds") || n.contains("dsi")
}

/// The size the monitor shows of a `buffer`, given the size `fb_var` the framebuffer driver reports (`xres`, `yres`) and the
/// connectors.
///
/// Rules: the base is `fb_var` when it is non-zero and fits the buffer, else the buffer. Among the connected connectors (those
/// reported enabled when any is, since a disabled one scans nothing) with a usable preferred mode, the primary is the built-in
/// panel (eDP, LVDS, DSI, first by name), else the one with the smallest mode, because the same buffer is scanned out on
/// every connector and the smallest shows the least. Its preferred mode is the visible size when it fits the base in both
/// dimensions; a larger mode (or a rotated one that does not fit) cannot be a part of the buffer, so the base stays. Nothing
/// readable gives the base. Sizes only: a rotated panel is not rotated.
pub fn visible_size(buffer: (u32, u32), fb_var: (u32, u32), connectors: &[Connector]) -> Visible {
    let fits = |m: (u32, u32), of: (u32, u32)| m.0 > 0 && m.1 > 0 && m.0 <= of.0 && m.1 <= of.1;
    let (base, base_src) = if fits(fb_var, buffer) && fb_var != buffer { (fb_var, "framebuffer reports it") } else { (buffer, "framebuffer size") };
    let connected: Vec<&Connector> = connectors.iter().filter(|c| c.connected && c.modes.iter().any(|m| m.0 > 0 && m.1 > 0)).collect();
    let on: Vec<&Connector> = connected.iter().copied().filter(|c| c.enabled == Some(true)).collect();
    let pool = if on.is_empty() { connected } else { on };
    let preferred = |c: &Connector| c.modes.iter().copied().find(|m| m.0 > 0 && m.1 > 0);
    let primary = pool.iter().filter(|c| is_internal(&c.name)).min_by(|a, b| a.name.cmp(&b.name)).or_else(|| pool.iter().min_by_key(|c| preferred(c).map_or(u64::MAX, |m| m.0 as u64 * m.1 as u64)));
    if let Some(c) = primary {
        if let Some(m) = preferred(c) {
            if fits(m, base) {
                let source = if m == buffer { format!("{} preferred mode, same as the buffer", c.name) } else { format!("{} preferred mode", c.name) };
                return Visible { width: m.0, height: m.1, source };
            }
            return Visible { width: base.0, height: base.1, source: format!("{} preferred mode {}x{} does not fit the buffer; {base_src}", c.name, m.0, m.1) };
        }
    }
    Visible { width: base.0, height: base.1, source: format!("{base_src}; no connected display mode readable") }
}

/// [`visible_size`] over the connectors the core's screen facts give.
pub fn visible_with(facts: &dyn iyakki_core_api::screenfacts::ScreenFacts, buffer: (u32, u32), fb_var: (u32, u32)) -> Visible {
    visible_size(buffer, fb_var, &facts.connectors())
}

/// Black out everything of a `pitch`-byte-per-row buffer of `rows` rows outside the top-left `w`x`h` pixels (`bytes` per pixel),
/// so a later mode change shows nothing odd. `mem` may be shorter than `pitch * rows`.
pub fn clear_outside(mem: &mut [u8], pitch: usize, rows: usize, w: usize, h: usize, bytes: usize) {
    let edge = (w * bytes).min(pitch);
    for y in 0..rows.min(mem.len().div_ceil(pitch.max(1))) {
        let start = y * pitch;
        let end = (start + pitch).min(mem.len());
        let from = if y < h { start + edge } else { start };
        if from < end {
            mem[from..end].fill(0);
        }
    }
}


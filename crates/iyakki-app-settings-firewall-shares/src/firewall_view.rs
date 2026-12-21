//! The second half of the Firewall panel: its chat tools, the dialogs, the drawing and the `SettingsPanel` calls (the state and the rules of
//! change are in `firewall.rs`).

use super::*;
use iyakki_ui_sdk::canvas::{fit, TextStyle};
use iyakki_settings_panel::cards as share_cards;

impl FirewallPanel {
    /// What a chat tool of the old page does, over the panel's port. `args` is the JSON text of the arguments. The core asks the person first for
    /// the tools whose spec says `ask`; the administrator check is made here as well, as on the old page.
    pub fn call_tool(&mut self, name: &str, args: &str) -> Result<String, String> {
        let a = Args::parse(args)?;
        if !self.port.borrow().is_admin() {
            self.audit("settings.denied", name);
            return Err("Only administrators can use the firewall tools.".into());
        }
        match name {
            "firewall_vpn_local_status" => Ok(if self.base()?.vpn_local { "The networks of a connected VPN count as the local network.".into() } else { "The networks of a connected VPN do not count as the local network.".into() }),
            "firewall_counters" => {
                let (total, recent) = self.port.borrow().blocked();
                let counts = self.port.borrow().rule_counts();
                let per: Vec<String> = counts.iter().map(|c| format!("rule {}: {} let in", c.0, c.1)).collect();
                Ok(format!("{total} connection(s) blocked since the rules were applied ({} recent attempts listed). {}", recent.len(), if per.is_empty() { "No counted rule has let anything in.".to_string() } else { per.join("; ") }))
            }
            "firewall_outgoing_status" => Ok(outgoing_line(&self.base()?.outgoing)),
            "firewall_vpn_local_set" => {
                let on = a.bool("on").ok_or("say on: true or false")?;
                if !self.port.borrow().writable() {
                    return Err("This window runs on another computer; it cannot change IYAKKI's firewall.".into());
                }
                let mut c = self.cfg()?;
                if c.vpn_local == on {
                    return Ok("No change: that is how it already is.".into());
                }
                c.vpn_local = on;
                let r = self.port.borrow_mut().apply(c).map_err(|e| format!("Not applied: {e}"))?;
                self.audit(if r.kept { "firewall.keep" } else { "firewall.apply" }, if on { "vpn networks count as local" } else { "vpn networks no longer count as local" });
                self.draft = None;
                Ok(format!("VPN networks {} the local network.{}", if on { "now count as" } else { "no longer count as" }, if r.kept { "" } else { " Keep it within 60 seconds on the Firewall page or it is taken back." }))
            }
            other => Err(format!("{other} is not a tool of this page.")),
        }
    }

    pub(super) fn modal_event(&mut self, ev: &UiEvent) {
        let Some(m) = self.modal.take() else { return };
        match m {
            Modal::Confirm(mut d, act) => {
                let r = match ev {
                    UiEvent::Key(k) => d.key(*k),
                    UiEvent::Action(a) => d.action(*a),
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
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Some(Modal::Confirm(d, act)),
                    DialogEvent::Cancel => {}
                    // the Material confirm answers `confirm` or `cancel` (F-SDK-811)
                    DialogEvent::Answer(id) if id != "confirm" => {}
                    DialogEvent::Answer(_) => {
                        if self.may_change() {
                            match act {
                                Act::Open => match self.cfg() {
                                    Ok(mut c) => {
                                        c.enabled = false;
                                        self.commit(c, "mode open", "The firewall is Open.");
                                    }
                                    Err(e) => self.fail(e),
                                },
                                Act::Remove(p, ids) => self.remove(p, &ids),
                                Act::DeleteRule(id) => self.delete_rule(id),
                                Act::DeleteOut(kind, id) => self.change_out(kind, id, true),
                            }
                        }
                    }
                }
            }
            Modal::Form(mut f, kind) => {
                let r = match ev {
                    UiEvent::Key(k) => f.key(*k),
                    UiEvent::Action(a) => f.action(*a),
                    UiEvent::Text(t) => f.text_in(t),
                    UiEvent::Wheel(n) => {
                        f.wheel(*n);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Cancel => {}
                    FormEvent::Submit => match self.submit(&kind, &f) {
                        Ok(msg) => {
                            if !msg.is_empty() {
                                self.ok(msg);
                            }
                            if let Some(k) = self.next_form.take() {
                                self.open_form(k);
                            }
                        }
                        Err(e) => {
                            f.set_error(Some(&e));
                            self.modal = Some(Modal::Form(f, kind));
                        }
                    },
                    _ => self.modal = Some(Modal::Form(f, kind)),
                }
            }
        }
    }

    fn draw_editor(&mut self, c: &mut dyn Canvas, cx: &UiCx, body: Rect) {
        let th = cx.colors();
        let m = cx.metrics();
        let gap = m.gap(Space::Sm);
        let (view, cfg) = match (self.port.borrow().view(), self.cfg()) {
            (Ok(v), Ok(cfg)) => (v, cfg),
            (Err(e), _) | (_, Err(e)) => {
                text_block(c, th, &m, body, &[(e, Ink::Bad)], TypeRole::Body);
                return;
            }
        };
        let writable = self.port.borrow().writable();
        let base = self.base().unwrap_or_else(|_| cfg.clone());
        let changes = self.draft.as_ref().map_or(0, |d| d.change_count(&base));
        let tab = self.tab();
        let (word, word_ink) = match (&view.status, tab) {
            (FwStatus::On | FwStatus::Pending { .. }, _) => ("FIREWALL ON", Ink::Good),
            (FwStatus::Off | FwStatus::OffThisBoot, TAB_ALLOWED) => ("FIREWALL OPEN", Ink::Warn),
            (FwStatus::Off | FwStatus::OffThisBoot, _) => ("FIREWALL OFF", Ink::Warn),
            _ => ("NOT PROTECTED", Ink::Bad),
        };
        // the page scrolls: the state word, the words, the list at a fixed height and the old buttons as groups of rows
        let btns = self.buttons();
        let mut lines: Vec<(String, Ink)> = match tab {
            TAB_RULES | TAB_OUTGOING => status_lines(&view, changes, writable),
            _ => {
                let mut l = vec![(Mode::of(&cfg).explain().to_string(), Ink::Muted)];
                l.extend(simple_status(&view, changes, writable));
                l
            }
        };
        if let Some(v) = self.port.borrow().vpn_line() {
            lines.push((v, Ink::Warn));
        }
        if tab == TAB_OUTGOING {
            lines.push((outgoing_line(&cfg.outgoing), Ink::Text));
            if cfg.outgoing.lists.rules.is_empty() && cfg.outgoing.lists.forwards.is_empty() && cfg.outgoing.lists.port_forwards.is_empty() {
                lines.push(("No outgoing, forwarding or port-forward rules yet. Add one below.".into(), Ink::Muted));
            }
        }
        if tab == TAB_RULES {
            let on: Vec<&str> = Preset::ALL.iter().filter(|p| cfg.has(**p)).map(|p| p.title()).collect();
            lines.push((format!("Presets on: {}. Ping: {}.", if on.is_empty() { "none".to_string() } else { on.join(", ") }, cfg.ping.label()), Ink::Muted));
            lines.push((outgoing_line(&cfg.outgoing), Ink::Muted));
            let (total, recent) = self.port.borrow().blocked();
            lines.push((format!("Blocked connections since the rules were applied: {total}."), Ink::Text));
            lines.extend(recent.iter().take(3).map(|b| (blocked_line(b), Ink::Muted)));
        }
        if let Some((t, good)) = &self.msg {
            lines.push((t.clone(), if *good { Ink::Good } else { Ink::Bad }));
        }
        let mut sc = self.scroll.take().unwrap_or_else(|| iyakki_ui_sdk::scrollarea::ScrollArea::new(A_SCROLL));
        sc.draw(c, th, &m, body, &mut |cc, v| {
            use iyakki_settings_panel::cards::{Ink as SInk, Tone as STone};
            use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
            let w = v.w;
            let big = m.size(TypeRole::Title);
            let head = fit(cc, big, word, TextStyle::Bold, w);
            cc.text(0.0, 0.0, big, ink(th, word_ink), &head, TextStyle::Bold);
            let top = big * 1.35;
            let used = text_block(cc, th, &m, Rect::new(0.0, top, w, 1.0e6), &lines, TypeRole::Small);
            let mut y = top + used + gap;
            let sink = SInk { th, m: &m };
            let cards = self.card_specs();
            let empty = cards.is_empty();
            for spec in &cards {
                y = share_cards::draw(sink, cc, 0.0, y, w, spec);
            }
            if empty {
                y += gap;
            }
            // the old buttons: what to do with the changes, then the list, then the rest
            let key_of = |b: &Btn| char::from_u32(b.action.saturating_sub(BTN)).unwrap_or(' ');
            let mut changes_rows = Vec::new();
            let mut list_rows = Vec::new();
            let mut more_rows = Vec::new();
            for b in &btns {
                let k = key_of(b);
                let row = SRow::new(&b.label, "", Control::Chevron, b.action);
                match k {
                    'k' | 'v' | 'y' | 'u' => changes_rows.push(if k == 'k' || k == 'y' { row.tone(STone::Good) } else { row }),
                    // Edit, Delete, Remove and the on/off switch are on the cards now; only the adders stay here
                    'a' | 'f' | 'p' => list_rows.push(row),
                    'e' | 'd' | 'x' if tab != TAB_RULES || k != 'x' || b.label != "On/off" => {}
                    _ => more_rows.push(row),
                }
            }
            for (title, rs) in [("Apply the changes", changes_rows), ("The list", list_rows), ("More", more_rows)] {
                if !rs.is_empty() {
                    y = rows::draw(sink, cc, 0.0, y, w, &Group::new(title, rs));
                }
            }
            y
        });
        self.scroll = Some(sc);
    }

    /// One card per row of the list of this tab (the presets: one per preset); the controls carry `CARD + 8 * index + part`.
    fn card_specs(&self) -> Vec<share_cards::CardSpec> {
        use iyakki_settings_panel::cards::Tone as STone;
        let tab = self.tab();
        let cfg = self.cfg().ok();
        let items: Vec<(String, String, String)> = if tab == TAB_PRESETS {
            Preset::ALL.iter().enumerate().map(|(i, p)| (i.to_string(), p.title().to_string(), p.explain().to_string())).collect()
        } else {
            self.list.items().iter().map(|it| (it.id.clone(), it.label.clone(), it.detail.clone())).collect()
        };
        items
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, detail))| {
                let at = |part: u32| CARD + 8 * i as u32 + part;
                let mut switch = None;
                let mut buttons = Vec::new();
                let mut menu_items = Vec::new();
                match tab {
                    TAB_PRESETS => {
                        let on = id.parse::<usize>().ok().and_then(|n| Preset::ALL.get(n)).is_some_and(|p| cfg.as_ref().is_some_and(|c| c.has(*p)));
                        switch = Some((on, at(2)));
                    }
                    TAB_RULES => {
                        let on = id.parse::<u32>().ok().and_then(|n| cfg.as_ref().and_then(|c| c.rules.iter().find(|r| r.id == n).map(|r| r.enabled))).unwrap_or(true);
                        switch = Some((on, at(2)));
                        buttons.push(("Edit".to_string(), at(3), true));
                        menu_items.push(("Delete".to_string(), at(4), true));
                    }
                    TAB_OUTGOING => {
                        buttons.push(("Edit".to_string(), at(3), true));
                        menu_items.push(("On/off".to_string(), at(5), false));
                        menu_items.push(("Delete".to_string(), at(4), true));
                    }
                    _ => menu_items.push(("Remove".to_string(), at(4), true)),
                }
                let has_menu = !menu_items.is_empty();
                share_cards::CardSpec {
                    name,
                    badges: Vec::new(),
                    state: detail,
                    tone: STone::Muted,
                    switch,
                    body: 0,
                    buttons,
                    menu: if has_menu { at(1) } else { 0 },
                    menu_items,
                    menu_open: has_menu && self.menu.as_deref() == Some(id.as_str()),
                    expanded: false,
                    focused: if tab == TAB_PRESETS { self.presets.cursor_id() == Some(id.as_str()) } else { self.list.cursor_id() == Some(id.as_str()) },
                    details: Vec::new(),
                    progress: None,
                }
            })
            .collect()
    }

    /// A control of card `i`: the cursor moves to that row first, then the old one-letter command runs on it.
    fn card_action(&mut self, i: usize, part: u32) {
        self.sync();
        let tab = self.tab();
        let id = if tab == TAB_PRESETS { i.to_string() } else { match self.list.items().get(i) { Some(it) => it.id.clone(), None => return } };
        let was_menu = self.menu.take();
        if tab != TAB_PRESETS {
            self.list.cursor_to(&id);
        }
        match (tab, part) {
            (_, 1) => self.menu = if was_menu.as_deref() == Some(id.as_str()) { None } else { Some(id) },
            (TAB_PRESETS, 2) => {
                if self.may_change() {
                    if let Some(p) = id.parse::<usize>().ok().and_then(|n| Preset::ALL.get(n).copied()) {
                        if self.edit(|c| c.set_preset(p, !c.has(p))).is_ok() {
                            self.audit("firewall.presets", "changed");
                            let on = self.cfg().is_ok_and(|c| c.has(p));
                            self.ok(format!("{} will be {} (not applied yet: y).", p.title(), if on { "allowed" } else { "switched off" }));
                        }
                    }
                }
            }
            (_, 2) | (_, 5) => self.command('x'),
            (_, 3) => self.command('e'),
            (_, 4) => self.command('d'),
            _ => {}
        }
        self.sync();
    }

    /// What follows an event: a tab change fills the lists, an activated row acts.
    fn after(&mut self) {
        self.sync();
        if let Some(id) = self.presets.take_activated() {
            if self.tab() == TAB_PRESETS && self.may_change() {
                if let Some(p) = id.parse::<usize>().ok().and_then(|i| Preset::ALL.get(i).copied()) {
                    if self.edit(|c| c.set_preset(p, !c.has(p))).is_ok() {
                        self.audit("firewall.presets", "changed");
                        let on = self.cfg().is_ok_and(|c| c.has(p));
                        self.ok(format!("{} will be {} (not applied yet: y).", p.title(), if on { "allowed" } else { "switched off" }));
                    }
                }
            }
        }
        if self.list.take_activated().is_some() && matches!(self.tab(), TAB_RULES | TAB_OUTGOING) {
            self.command('e');
        }
        self.sync();
    }
}

impl SettingsPanel for FirewallPanel {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Firewall".into()
    }

    fn area(&self) -> &'static str {
        crate::AREA
    }

    fn group(&self) -> &'static str {
        crate::GROUP
    }

    fn keywords(&self) -> &'static str {
        crate::keywords_of(ID)
    }

    fn gate(&self) -> Gate {
        Gate::ADMIN
    }

    fn port(&self) -> &'static str {
        "FirewallSettingsPort"
    }

    fn summary(&self) -> Option<String> {
        let (v, c) = (self.port.borrow().view().ok()?, self.port.borrow().config().ok()?);
        Some(format!("Firewall {}, {} allowed in", v.status.headline().to_lowercase(), c.rules.iter().filter(|r| r.enabled).count() + c.presets.len()))
    }

    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("firewall_vpn_local_status", "Say whether the networks of a connected VPN count as the local network for the firewall presets, ping and remote diagnostics.", none, false),
            ToolSpec::new("firewall_counters", "Say how many connections the firewall blocked since its rules were applied and how many each counted rule (a rule of the Firewall page, a preset) has let in.", none, false),
            ToolSpec::new("firewall_outgoing_status", "Say whether the firewall filters outgoing connections, forwards traffic or port-forwards, and how many rules of each kind are in force.", none, false),
            ToolSpec::new("firewall_vpn_local_set", "Let the networks of a connected VPN count as the local network (on) or not (off). The person approves a card first.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
        ]
    }

    /// F-SDK-2900: the host forwards the page's tool calls here. The same code as `call_tool` (the port, the administrator check, the audit line and
    /// the words of a refusal), so the tool and the page cannot drift apart. To remove: delete this with `runs_tools`, as the trait default does.
    fn runs_tools(&self) -> bool {
        true
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        self.call_tool(tool, args_json)
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if self.modal.is_some() {
            self.modal_event(ev);
            self.sync();
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.menu.take().is_some() {
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            UiEvent::Action(a) if self.tabs.owns(*a) => {
                self.tabs.action(*a);
            }
            UiEvent::Key(k @ (UiKey::Left | UiKey::Right)) if self.tabs.key(*k) => {}
            _ if self.tab() == TAB_STATUS => {
                // the Status view is drawn at an offset in the pane: a finger that began on it is told in its own coordinates
                let own = match ev {
                    UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::DragStart { x, y }) => UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::DragStart { x: x - self.status_at.0, y: y - self.status_at.1 }),
                    other => other.clone(),
                };
                self.app.event(&own, cx);
                if self.opened.take() {
                    self.tabs.set_selected(TAB_ALLOWED);
                    self.ok("The rules are changed here: Add, Remove, then Keep within 60 seconds.");
                }
            }
            UiEvent::Action(a) if (CARD..CARD + 8 * 512).contains(a) => self.card_action(((*a - CARD) / 8) as usize, (*a - CARD) % 8),
            UiEvent::Action(a) if (BTN..CARD).contains(a) => {
                if let Some(k) = char::from_u32(*a - BTN) {
                    self.command(k);
                }
            }
            UiEvent::Action(a) if self.tab() == TAB_PRESETS && self.presets.owns(*a) => {
                self.presets.action(*a);
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
            }
            UiEvent::Key(UiKey::Char(k)) => self.command(*k),
            UiEvent::Key(k) => {
                let page = matches!(k, UiKey::PageUp | UiKey::PageDown | UiKey::Home | UiKey::End);
                let l = if self.tab() == TAB_PRESETS { &mut self.presets } else { &mut self.list };
                if page || !l.key(*k) {
                    if let Some(sc) = self.scroll.as_mut() {
                        sc.key(*k);
                    }
                }
            }
            UiEvent::Wheel(n) => {
                if let Some(sc) = self.scroll.as_mut() {
                    sc.wheel(*n);
                }
            }
            // a finger dragging the rows of the list on the page, or the page itself
            UiEvent::Gesture(_) => {
                if let Some(sc) = self.scroll.as_mut() {
                    sc.event(ev);
                }
            }
            UiEvent::Action(a) if self.scroll.as_ref().is_some_and(|s| s.owns(*a)) => {
                if let Some(sc) = self.scroll.as_mut() {
                    sc.action(*a);
                }
            }
            other => {
                if let Some(sc) = self.scroll.as_mut() {
                    sc.event(other);
                }
            }
        }
        if let Some(i) = self.tabs.take_changed() {
            self.msg = None;
            if i == TAB_STATUS {
                // the Status view shows the facts as of its last read: read again when the person comes to it
                self.app.event(&UiEvent::Key(UiKey::Char('r')), cx);
            }
        }
        self.after();
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.sync();
        let m = cx.metrics();
        let (w, h) = c.size();
        let pad = m.gap(Space::Md);
        let area = Rect::new(pad, pad, (w - 2.0 * pad).max(0.0), (h - 2.0 * pad).max(0.0));
        let used = self.tabs.draw(c, cx.colors(), &m, area);
        let top = area.y + used + m.gap(Space::Sm);
        let body = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
        if self.tab() == TAB_STATUS {
            self.status_at = (body.x, body.y);
            let app = &mut self.app;
            c.clipped(body, &mut |cc| {
                let mut oc = OffsetCanvas { inner: cc, dx: body.x, dy: body.y, w: body.w, h: body.h };
                app.view(&mut oc, cx);
            });
        } else {
            self.draw_editor(c, cx, body);
        }
        let th = cx.colors();
        match &self.modal {
            Some(Modal::Confirm(d, _)) => { d.run(cx.now_ms); d.draw(c, th, &m, Rect::new(0.0, 0.0, w, h)); },
            Some(Modal::Form(f, _)) => { f.run(cx.now_ms); f.draw(c, th, &m, Rect::new(0.0, 0.0, w, h)); },
            None => {}
        }
    }
}

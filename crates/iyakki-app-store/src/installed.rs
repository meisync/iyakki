//! The Installed page of STORE (rows F-SDK-1560 and F-SDK-1563): what is installed by type, how each item stands, and the changes the person asks for. The person's own arrangement is
//! here too (`org.rs`): own titles, tags and groups, a grouped view with headings that fold, the Updates and Tag chips, and the Drivers chip (`drivers.rs`). **Nothing changes without a card or a
//! question first:** an update shows what it would change (versions, new permissions, warnings) before it is applied; Update all, going back a version and a removal each ask
//! in a Material dialog; a removal that would take data with it offers to keep it, and deleting it needs the item's name typed. The app reads and writes nothing itself: every
//! call is the port's, and the port's refusal is the sentence shown.

use iyakki_ui_sdk::store::InstStatus;

use super::*;

/// The most lines of the update-all list the question shows.
const UPDATE_ALL_LINES: usize = 40;

impl StoreApp {
    pub(crate) fn installed_item(&self, key: &str) -> Option<&InstalledItem> {
        self.inst.iter().find(|i| i.key == key)
    }

    /// Read what the open page needs: the installed list where it is shown, the settings where they are shown.
    pub(crate) fn load_installed(&mut self) {
        let here = self.section == Section::Installed || matches!(self.view, View::InstalledItem(_) | View::Update(_));
        if here {
            self.inst = self.port.installed();
            self.rebuild_installed();
        }
        if self.section == Section::Settings {
            self.settings = self.port.settings();
        }
        self.load_setup();
        if self.section == Section::Publishers {
            self.publishers = self.port.publishers();
            self.rebuild_publishers();
        }
        if self.drivers_shown() || matches!(self.view, View::Driver(_)) {
            self.drivers = self.port.drivers();
            self.rebuild_drivers();
        }
    }

    /// The items the type chip, the Updates chip and the tag chip keep, in the order the list shows them.
    fn installed_passing(&self) -> Vec<&InstalledItem> {
        let order = |t: &str| TYPE_LABELS.iter().position(|x| *x == t).unwrap_or(TYPE_LABELS.len());
        let mut shown: Vec<&InstalledItem> = self
            .inst
            .iter()
            .filter(|i| self.inst_type.is_none_or(|t| i.type_label == TYPE_LABELS[t]))
            .filter(|i| !self.inst_updates || i.can_update || matches!(i.status, InstStatus::Update(_)))
            .filter(|i| self.inst_tag.as_ref().is_none_or(|t| self.org.tags_of(&i.id()).contains(t)))
            .collect();
        shown.sort_by(|a, b| order(&a.type_label).cmp(&order(&b.type_label)).then(self.org.title(&a.id(), &a.title).to_lowercase().cmp(&self.org.title(&b.id(), &b.title).to_lowercase())));
        shown
    }

    /// The items of one group (`None`: Ungrouped) in the order the person put them (F-SDK-2481); the rest keep the list's order after them.
    fn in_their_order<'a>(&self, group: Option<&str>, items: Vec<&'a InstalledItem>) -> Vec<&'a InstalledItem> {
        let keys: Vec<String> = items.iter().map(|i| i.id()).collect();
        self.org.arrange(group, keys).into_iter().filter_map(|k| items.iter().copied().find(|i| i.id() == k)).collect()
    }

    /// The items listed with this one's group, in the order they are listed now (the keys of the arrangement).
    fn group_mates(&self, key: &str) -> Vec<String> {
        let g = self.org.group_of(key).map(|g| g.id.clone());
        let same: Vec<&InstalledItem> = self.installed_passing().into_iter().filter(|i| self.org.group_of(&i.id()).map(|x| x.id.clone()) == g).collect();
        self.in_their_order(g.as_deref(), same).into_iter().map(|i| i.id()).collect()
    }

    /// Move the item under the cursor one place up or down inside its group (the keys `[` and `]`).
    pub fn nudge_current(&mut self, delta: i32) {
        let Some(list_id) = self.inst_list.cursor_id().map(str::to_string) else { return };
        self.nudge_installed(&list_id, delta);
    }

    /// Move an installed item (its list key) one place up (-1) or down (+1) inside its group.
    pub fn nudge_installed(&mut self, list_id: &str, delta: i32) {
        if self.org.view != "groups" {
            return self.say("Arrange the list by your groups first (the View chip); the order is the order inside a group.", false);
        }
        let Some(key) = self.installed_item(list_id).map(|i| i.id()) else { return self.say("Move an item, not a heading.", false) };
        let mates = self.group_mates(&key);
        match self.port.nudge_item(&key, &mates, delta) {
            Ok(m) => {
                self.org = self.port.org();
                self.rebuild_installed();
                self.inst_list.cursor_to(list_id);
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// A drag of one row onto another (or a drop): onto a group's heading it goes last in that group, onto an item it goes in that item's group just before it.
    pub fn drop_installed(&mut self, from: &str, onto: &str) {
        if from == onto {
            return;
        }
        if self.org.view != "groups" {
            return self.say("Arrange the list by your groups first (the View chip); then items can be dragged between groups.", false);
        }
        let Some(key) = self.installed_item(from).map(|i| i.id()) else { return self.say("Drag an item, not a heading.", false) };
        let (group, before) = match onto.strip_prefix("head:") {
            Some("-") => (String::new(), String::new()),
            Some(g) => (g.to_string(), String::new()),
            None => {
                let Some(t) = self.installed_item(onto).map(|i| i.id()) else { return };
                (self.org.group_of(&t).map(|g| g.id.clone()).unwrap_or_default(), t)
            }
        };
        self.place_installed(from, &key, &group, &before);
    }

    /// Put an installed item (list key `from`, arrangement key `key`) in a group before another item of it, through the port.
    pub(crate) fn place_installed(&mut self, from: &str, key: &str, group: &str, before: &str) {
        match self.port.place_item(key, group, before) {
            Ok(m) => {
                self.org = self.port.org();
                self.rebuild_installed();
                self.inst_list.cursor_to(from);
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The list key of an installed item named by its `kind:name`.
    pub(crate) fn installed_key_of(&self, id: &str) -> Option<String> {
        self.inst.iter().find(|i| i.id() == id).map(|i| i.key.clone())
    }

    fn installed_card(&self, i: &InstalledItem) -> Item {
        let key = i.id();
        let group = self.org.group_of(&key).map(|g| g.name.clone()).unwrap_or_default();
        let sub = [i.type_label.as_str(), i.version.as_str(), i.publisher.as_str(), i.summary.as_str(), group.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        let mut detail = vec![i.status.label()];
        if let Some(p) = &i.pinned {
            detail.push(format!("pinned at {p}"));
        }
        detail.extend(self.org.tags_of(&key).iter().map(|t| format!("#{t}")));
        let state = match &i.status {
            InstStatus::On => TileStatus::Installed,
            InstStatus::Off => TileStatus::NotInstalled,
            InstStatus::Update(_) => TileStatus::UpdateAvailable,
            InstStatus::Revoked => TileStatus::Failed,
        };
        let it = Item::new(&i.key, self.org.title(&key, &i.title)).with_sub(&sub).with_detail(&detail.join(" · ")).with_tile(tile_icon(&i.name, &i.type_label, &i.kind), state);
        // the tile's one primary action: Update when there is a newer version, else Open when it is an app the person can open
        if i.can_update {
            it.with_buttons(&["Update"])
        } else if i.open.is_some() {
            it.with_buttons(&["Open"])
        } else {
            it
        }
    }

    pub(crate) fn rebuild_installed(&mut self) {
        let shown = self.installed_passing();
        // an empty group stays as a place to put things, unless a chip is narrowing the list
        let narrowing = self.inst_type.is_some() || self.inst_updates || self.inst_tag.is_some();
        let head = |id: &str, label: &str, folded: bool, n: usize, swatch: u8| {
            let h = Item::new(&format!("head:{id}"), label).with_heading().with_number(if folded { "[+]" } else { "[-]" }).with_detail(&n.to_string());
            if swatch > 0 {
                h.with_swatch(swatch)
            } else {
                h
            }
        };
        let mut rows: Vec<Item> = Vec::new();
        match self.org.view.as_str() {
            "groups" => {
                for g in &self.org.groups {
                    let mine: Vec<&InstalledItem> = shown.iter().copied().filter(|i| self.org.group_of(&i.id()).is_some_and(|x| x.id == g.id)).collect();
                    let mine = self.in_their_order(Some(&g.id), mine);
                    if mine.is_empty() && narrowing {
                        continue;
                    }
                    rows.push(head(&g.id, &g.name, g.collapsed, mine.len(), g.colour + 1));
                    if !g.collapsed {
                        rows.extend(mine.into_iter().map(|i| self.installed_card(i)));
                    }
                }
                let loose: Vec<&InstalledItem> = shown.iter().copied().filter(|i| self.org.group_of(&i.id()).is_none()).collect();
                let loose = self.in_their_order(None, loose);
                if !(loose.is_empty() && narrowing) {
                    let folded = self.folded.contains("-");
                    rows.push(head("-", "Ungrouped", folded, loose.len(), 0));
                    if !folded {
                        rows.extend(loose.into_iter().map(|i| self.installed_card(i)));
                    }
                }
            }
            v @ ("category" | "kind" | "source") => {
                let label = |i: &InstalledItem| -> String {
                    match v {
                        "category" => i.categories.first().cloned().unwrap_or_else(|| "Uncategorised".into()),
                        "kind" => i.type_label.clone(),
                        _ => i.source.clone(),
                    }
                };
                let mut names: Vec<String> = shown.iter().map(|i| label(i)).collect();
                names.sort();
                names.dedup();
                // "Uncategorised" goes last
                names.sort_by_key(|n| n == "Uncategorised");
                for n in names {
                    let mine: Vec<&InstalledItem> = shown.iter().copied().filter(|i| label(i) == n).collect();
                    let folded = self.folded.contains(&n);
                    rows.push(head(&n, &n, folded, mine.len(), 0));
                    if !folded {
                        rows.extend(mine.into_iter().map(|i| self.installed_card(i)));
                    }
                }
            }
            _ => rows.extend(shown.iter().map(|i| self.installed_card(i))),
        }
        self.inst_list.set_items(rows);
        // tiles in every arrangement (F-SDK-8623: the tile grid carries a tile between groups the way the card rows did)
        self.inst_list.style = ListStyle::Tiles;
        // in the groups arrangement a finger can carry a tile: a long press picks it up, a mark shows where it lands, lifting drops it (the mouse and the keys already could)
        self.inst_list.reorder = self.org.view == "groups";
    }

    fn cycle_type(&mut self) {
        self.inst_type = match self.inst_type {
            None => Some(0),
            Some(i) if i + 1 < TYPE_LABELS.len() => Some(i + 1),
            Some(_) => None,
        };
        self.rebuild_installed();
        if self.drivers_shown() {
            self.drivers = self.port.drivers();
            self.rebuild_drivers();
        }
    }

    pub(crate) fn drivers_shown(&self) -> bool {
        self.section == Section::Installed && self.inst_type.is_some_and(|t| TYPE_LABELS[t] == "Drivers")
    }

    fn cycle_tag(&mut self) {
        let all = self.org.all_tags();
        self.inst_tag = match &self.inst_tag {
            None => all.first().map(|t| t.0.clone()),
            Some(c) => all.iter().position(|x| x.0 == *c).and_then(|i| all.get(i + 1)).map(|t| t.0.clone()),
        };
        self.rebuild_installed();
    }

    fn cycle_view(&mut self) {
        const VIEWS: [&str; 5] = ["", "groups", "category", "kind", "source"];
        let at = VIEWS.iter().position(|v| *v == self.org.view).unwrap_or(0);
        let next = VIEWS[(at + 1) % VIEWS.len()];
        match self.port.set_org_view(next) {
            Ok(_) => {
                self.org = self.port.org();
                self.rebuild_installed();
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The primary button of an installed tile: Update when there is a newer version, else Open.
    fn installed_primary(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if it.can_update {
            self.start_update(key);
        } else {
            self.open_app(key);
        }
    }

    fn open_installed(&mut self, key: &str) {
        if let Some(it) = self.installed_item(key).cloned() {
            self.scroll.to_top();
            self.rating = self.port.rating(&it.id());
            self.load_snaps(key);
            self.view = View::InstalledItem(key.to_string());
        }
    }

    fn leave_item(&mut self) {
        self.scroll.to_top();
        self.view = View::Browse;
        self.load();
    }

    // ---- events

    /// A heading of the list was activated: a group or a plain heading folds or opens.
    fn open_installed_or_fold(&mut self, id: &str) {
        let Some(head) = id.strip_prefix("head:") else { return self.open_installed(id) };
        if let Some(g) = self.org.groups.iter().find(|g| g.id == head) {
            let id = g.id.clone();
            match self.port.toggle_group(&id) {
                Ok(_) => self.org = self.port.org(),
                Err(e) => self.say(e, false),
            }
        } else if !self.folded.remove(head) {
            self.folded.insert(head.to_string());
        }
        self.rebuild_installed();
    }

    pub(crate) fn installed_event(&mut self, ev: &UiEvent) -> Flow {
        if self.drivers_shown() {
            match ev {
                UiEvent::Action(A_ITYPE) => self.cycle_type(),
                UiEvent::Action(A_REFRESH) => self.refresh(),
                _ => return self.drivers_event(ev),
            }
            return Flow::Stay;
        }
        match ev {
            // Esc puts a carried row down before it does anything else
            UiEvent::Key(UiKey::Esc) if self.inst_list.carrying().is_some() => {
                self.inst_list.key(UiKey::Esc);
            }
            UiEvent::Key(UiKey::Esc) => {
                if self.inst_list.pick.filter().is_empty() {
                    return Flow::Back;
                }
                self.inst_list.pick.set_filter("");
            }
            UiEvent::Action(a) if self.inst_list.owns(*a) => {
                self.inst_list.action(*a);
                if let Some((id, _)) = self.inst_list.take_button() {
                    self.installed_primary(&id);
                }
                if let Some(id) = self.inst_list.take_activated() {
                    self.open_installed_or_fold(&id);
                }
            }
            UiEvent::Action(A_ITYPE) => self.cycle_type(),
            // the end of a finger drag that the list took as a scroll is not a drop on the row it ended over
            UiEvent::Drop { .. } if std::mem::take(&mut self.scrolled_by_drag) => {}
            UiEvent::Drop { from, to } if self.inst_list.owns(*from) && self.inst_list.owns(*to) => {
                if let (Some(f), Some(t)) = (self.inst_list.row_id(*from), self.inst_list.row_id(*to)) {
                    self.drop_installed(&f, &t);
                }
            }
            UiEvent::Key(UiKey::Char('[')) => self.nudge_current(-1),
            UiEvent::Key(UiKey::Char(']')) => self.nudge_current(1),
            UiEvent::Action(A_IUPDATES) => {
                self.inst_updates = !self.inst_updates;
                self.rebuild_installed();
            }
            UiEvent::Action(A_ITAG) => self.cycle_tag(),
            UiEvent::Action(A_IVIEW) => self.cycle_view(),
            UiEvent::Action(A_NEW_GROUP) => self.open_new_group(),
            UiEvent::Action(A_MANAGE_GROUPS) => {
                self.scroll.to_top();
                self.view = View::Groups;
            }
            UiEvent::Action(A_UPDATE_ALL) => self.ask_update_all(),
            UiEvent::Action(A_REFRESH) => self.refresh(),
            UiEvent::Wheel(n) => {
                self.inst_list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                if self.inst_list.gesture(g) && matches!(g, Gesture::DragEnd { .. }) {
                    self.scrolled_by_drag = true;
                }
                if let Some((from, onto)) = self.inst_list.take_dropped() {
                    self.drop_installed(&from, &onto);
                }
            }
            UiEvent::Text(t) => self.inst_list.text(t),
            UiEvent::Key(k) => {
                self.inst_list.key(*k);
                if let Some(id) = self.inst_list.take_activated() {
                    self.open_installed_or_fold(&id);
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    pub(crate) fn installed_item_event(&mut self, ev: &UiEvent) -> Flow {
        let View::InstalledItem(key) = self.view.clone() else { return Flow::Stay };
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => self.leave_item(),
            UiEvent::Key(UiKey::Char('u')) | UiEvent::Action(A_UPDATE) => self.start_update(&key),
            UiEvent::Key(UiKey::Char('t')) | UiEvent::Action(A_TOGGLE) => self.toggle_item(&key),
            UiEvent::Key(UiKey::Char('p')) | UiEvent::Action(A_PIN) => self.pin_item(&key),
            UiEvent::Key(UiKey::Char('b')) | UiEvent::Action(A_ROLLBACK) => self.ask_rollback(&key),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_REMOVE) => self.ask_remove_installed(&key),
            UiEvent::Key(UiKey::Char('d')) | UiEvent::Action(A_RESTORE) => self.open_restore(&key),
            UiEvent::Key(UiKey::Char('c')) | UiEvent::Action(A_REFRESH) => self.refresh(),
            UiEvent::Key(UiKey::Char('o')) | UiEvent::Action(A_OPEN_APP) => self.open_app(&key),
            UiEvent::Key(UiKey::Char('n')) | UiEvent::Action(A_RENAME) => self.open_rename_current(),
            UiEvent::Key(UiKey::Char('g')) | UiEvent::Action(A_MOVE) => self.open_move_current(),
            UiEvent::Action(a) if self.rating_action(*a) => {}
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_TAGS) => self.open_tags_current(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// Open the app the installed item is: the shell opens it (`take_request`).
    pub fn open_app(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        match it.open {
            Some(o) => self.request = Some(o),
            None => self.say(format!("There is nowhere to open {} from your account.", it.title), false),
        }
    }

    pub(crate) fn update_event(&mut self, ev: &UiEvent) -> Flow {
        let View::Update(card) = self.view.clone() else { return Flow::Stay };
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('n')) | UiEvent::Action(A_CANCEL | A_BACK) => {
                self.back_to_item(&card.key);
                self.say("Nothing was updated.", true);
            }
            UiEvent::Key(UiKey::Char('y') | UiKey::Enter) | UiEvent::Action(A_CONFIRM) => self.confirm_update(&card.key),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    pub(crate) fn back_to_item(&mut self, key: &str) {
        self.scroll.to_top();
        self.view = if self.installed_item(key).is_some() { View::InstalledItem(key.to_string()) } else { View::Browse };
    }

    // ---- the changes

    /// Download and check the newer version and show what it would change. Nothing is updated.
    pub fn start_update(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if let Some(p) = &it.pinned {
            self.say(format!("{} is pinned at {p}. Press p to unpin it first.", it.title), false);
            return;
        }
        if !it.can_update {
            self.say(format!("{}: {}.", it.title, it.check), it.check == "Up to date");
            return;
        }
        self.start_job(StoreJob::PlanUpdate { key: key.to_string() }, false);
    }

    /// The person said Update on the card.
    pub fn confirm_update(&mut self, key: &str) {
        self.start_job(StoreJob::ApplyUpdate { key: key.to_string() }, false);
    }

    pub fn toggle_item(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if !it.can_toggle {
            self.say(format!("{} is part of the system and cannot be turned off.", it.title), false);
            return;
        }
        match self.port.set_enabled(key, it.status == InstStatus::Off) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn pin_item(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if it.pinned.is_none() && !it.can_pin {
            self.say(format!("{} has nothing to update, so there is nothing to pin.", it.title), false);
            return;
        }
        match self.port.set_pinned(key, it.pinned.is_none()) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn ask_rollback(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        let Some(prev) = it.previous.clone() else {
            self.say(format!("{} has no earlier version kept to go back to.", it.title), false);
            return;
        };
        let text = format!("Go back from {} to {prev}? It is pinned at {prev}, so the update does not come straight back; unpin it to update again.", it.version);
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Go back to {prev}?"), &text, "Go back", true));
        self.confirm = Some(Ask::Rollback { key: key.into() });
    }

    pub(crate) fn rollback_now(&mut self, key: &str) {
        match self.port.rollback(key) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// What Update all would do, then ask.
    pub fn ask_update_all(&mut self) {
        let rows = self.port.update_all_preview();
        if rows.is_empty() {
            self.say("Everything is up to date as far as your catalogs say. Check for news looks again.", true);
            return;
        }
        let mut text = String::from("These will be updated. Items that ask for new permissions, are pinned or come from another store are skipped; you update those one at a time.\n");
        for (title, change, ok) in rows.iter().take(UPDATE_ALL_LINES) {
            text.push_str(&format!("\n{title}  {change}{}", if *ok { "" } else { "  (skipped)" }));
        }
        self.dlg = Some(Dialog::ask(A_DIALOG, "Update all?", &text, "Update all", false));
        self.confirm = Some(Ask::UpdateAll);
    }

    pub(crate) fn update_all_now(&mut self) {
        self.start_job(StoreJob::UpdateAll, false);
    }

    /// Show what removing would do and ask.
    pub fn ask_remove_installed(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if !it.removable {
            self.say(format!("{} is part of the system and cannot be removed.", it.title), false);
            return;
        }
        let plan = match self.port.plan_remove(key) {
            Ok(p) => p,
            Err(e) => return self.say(e, false),
        };
        let mut text = format!("Remove {}?\n", plan.title);
        for r in &plan.removes {
            text.push_str(&format!("\n- {r}"));
        }
        if !plan.dependents.is_empty() {
            text.push_str(&format!("\n\nThese use it and may stop working: {}.", plan.dependents.join(", ")));
        }
        if plan.has_data() {
            let names: Vec<String> = plan.data.iter().map(|(n, b)| format!("{n} ({})", size_text(*b))).chain(plan.vault.iter().map(|v| format!("vault entry {v}"))).collect();
            text.push_str(&format!("\n\nIts data is kept unless you choose to delete it: {}.", names.join(", ")));
        } else {
            text.push_str("\n\nIt keeps no data of its own.");
        }
        if !plan.note.is_empty() {
            text.push_str(&format!("\n\n{}", plan.note));
        }
        let title = format!("Remove {}?", plan.title);
        self.dlg = Some(if plan.has_data() { Dialog::new(A_DIALOG, &title, &text, &["Cancel", "Remove and delete its data", "Remove, keep its data", "Export its data first"]) } else { Dialog::ask(A_DIALOG, &title, &text, "Remove", true) });
        self.confirm = Some(Ask::RemoveInstalled { key: key.into(), has_data: plan.has_data() });
    }

    pub(crate) fn remove_installed_now(&mut self, key: &str, delete_data: bool, typed: &str) {
        match self.port.remove_installed(key, delete_data, typed) {
            Ok(m) => {
                self.leave_item();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Deleting data too: the item's name is typed first.
    pub(crate) fn ask_delete_data(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        let f = ModalForm::new(A_FORM, &format!("Delete the data of {}?", it.title)).with_submit("Delete data and remove").with_note("Its data folders and vault entries are deleted for good. Type the item's name to go on.").text("Item name", "", &it.name).required();
        self.form = Some((FormFor::DeleteData { key: key.into() }, f));
    }

    // ---- drawing

    /// The chips and the list of the Installed page (or the Drivers page when that chip is chosen).
    pub(crate) fn draw_installed_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, now_ms: u64) {
        let (w, h) = c.size();
        let mut cc = HitClip::over(c, PageView { w, top: 0.0, h }, m.min_target());
        let mut y = area.y;
        if self.inst.is_empty() && !self.drivers_shown() {
            let t = if self.on { "Nothing is installed yet. Discover lists what the catalogs offer." } else { "Nothing is installed yet. The catalogs are switched off: an administrator turns them on in Settings." };
            para(&mut cc, th, m, area.x, y, area.w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, t);
            return;
        }
        let kind = format!("Type: {}", self.inst_type.map_or("All", |t| TYPE_LABELS[t]));
        let mut specs = vec![ButtonSpec::new(&kind, A_ITYPE, self.inst_type.is_some())];
        let updatable = self.inst.iter().filter(|i| i.can_update).count();
        let updates = format!("Updates: {updatable}");
        let tag = format!("Tag: {}", self.inst_tag.as_deref().unwrap_or("All"));
        let view = format!("View: {}", org::view_label(&self.org.view));
        if !self.drivers_shown() {
            specs.push(ButtonSpec::new(&updates, A_IUPDATES, self.inst_updates));
            if !self.org.all_tags().is_empty() {
                specs.push(ButtonSpec::new(&tag, A_ITAG, self.inst_tag.is_some()));
            }
            specs.push(ButtonSpec::new(&view, A_IVIEW, !self.org.view.is_empty()));
            if self.org.view == "groups" {
                specs.push(ButtonSpec::new("New group", A_NEW_GROUP, false));
                if !self.org.groups.is_empty() {
                    specs.push(ButtonSpec::new("Manage groups", A_MANAGE_GROUPS, false));
                }
            }
            if updatable > 0 {
                specs.push(ButtonSpec::new("Update all", A_UPDATE_ALL, true));
            }
        }
        specs.push(ButtonSpec::new("Check for news", A_REFRESH, false));
        let chips_end = widgets::button_flow(&mut cc, th, m, Rect::new(area.x, y, area.w, 0.0), &neutral(&specs)).bottom + m.gap(Space::Sm);
        let card_room = MIN_LIST_CARDS * (m.size(TypeRole::Body) + m.size(TypeRole::Small)) + m.control_h();
        if area.y + area.h - chips_end >= card_room {
            y = chips_end;
        }
        let rest = Rect::new(area.x, y, area.w, (area.y + area.h - y).max(0.0));
        if self.drivers_shown() {
            self.draw_drivers_list(&mut cc, th, m, rest, now_ms);
            return;
        }
        self.inst_list.clock_ms = now_ms;
        self.inst_list.draw(&mut cc, th, m, rest);
    }

    /// The buttons an installed item's page offers.
    pub(crate) fn installed_buttons(&self, key: &str) -> Vec<Btn> {
        let mut v = Vec::new();
        let Some(it) = self.installed_item(key) else { return v };
        if it.open.is_some() {
            v.push(btn("Open", A_OPEN_APP, false, Some("o")));
        }
        if it.can_update {
            v.push(btn("Update", A_UPDATE, true, Some("u")));
        }
        if it.can_toggle {
            v.push(btn(if it.status == InstStatus::Off { "Turn on" } else { "Turn off" }, A_TOGGLE, false, Some("t")));
        }
        if it.pinned.is_some() {
            v.push(btn("Unpin", A_PIN, false, Some("p")));
        } else if it.can_pin {
            v.push(btn("Pin this version", A_PIN, false, Some("p")));
        }
        if let Some(p) = &it.previous {
            v.push(btn(&format!("Go back to {p}"), A_ROLLBACK, false, Some("b")));
        }
        if !self.snaps.is_empty() {
            v.push(btn("Restore data", A_RESTORE, false, Some("d")));
        }
        if it.removable {
            v.push(Btn { danger: true, ..btn("Remove", A_REMOVE, false, Some("r")) });
        }
        v.push(btn("Rename", A_RENAME, false, Some("n")));
        v.push(btn("Tags", A_TAGS, false, Some("a")));
        v.push(btn("Group", A_MOVE, false, Some("g")));
        v.push(btn("Check for news", A_REFRESH, false, Some("c")));
        v
    }

    pub(crate) fn draw_installed_item(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, key: &str) -> f32 {
        let Some(it) = self.installed_item(key).cloned() else { return 0.0 };
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        let small = m.size(TypeRole::Small);
        let status_color = match it.status {
            InstStatus::On => th.ok,
            InstStatus::Update(_) => th.accent,
            InstStatus::Off => th.amber,
            InstStatus::Revoked => th.err,
        };
        let mut x = 0.0;
        let parts: [(String, [u8; 4]); 3] = [(it.status.label(), status_color), (format!("  {}", it.check), th.muted), (format!("  {} · {}", it.type_label, it.version), th.muted)];
        for (t, col) in &parts {
            let w = c.measure(small, t, TextStyle::Bold);
            c.text(x, y, small, *col, t, TextStyle::Bold);
            x += w;
        }
        y += m.leading(small) + gap;
        if !it.summary.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &it.summary) + gap;
        }
        if let Some(p) = &it.pinned {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, &format!("Pinned at {p}: updates skip it until you unpin it."));
        }
        if let Some(l) = &it.latest {
            y = heading(c, th, m, y + gap, view_w, "A newer version");
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &format!("{} -> {l}", it.version));
            if !it.changelog.is_empty() {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &it.changelog);
            }
        }
        y = heading(c, th, m, y + gap, view_w, "Details");
        let rows = [
            ("Type", it.type_label.clone()),
            ("Version", it.version.clone()),
            ("Kept for going back", it.previous.clone().unwrap_or_default()),
            ("Publisher", it.publisher.clone()),
            ("Installed for", if it.shared { "everyone".to_string() } else { "you".to_string() }),
            ("Size", size_text(it.size)),
        ];
        for (k, v) in rows {
            if !v.is_empty() {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{k}: {v}"));
            }
        }
        if it.builtin {
            y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Part of IYAKKI: it changes only when the system is updated.");
        }
        y = self.draw_snaps(c, th, m, y + gap, view_w);
        y = self.draw_mine(c, th, m, y + gap, view_w, &it.id());
        y + gap
    }

    pub(crate) fn update_buttons(&self, card: &UpdateCard) -> Vec<Btn> {
        vec![btn(if card.needs_ack() { "Update anyway" } else { "Update" }, A_CONFIRM, true, Some("y")), btn("Cancel", A_CANCEL, false, Some("Esc"))]
    }

    pub(crate) fn draw_update(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, card: &UpdateCard) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &format!("{} -> {}", card.from, card.to)) + gap;
        if !card.changelog.is_empty() {
            y = heading(c, th, m, y, view_w, "What is new");
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &card.changelog);
        }
        y = heading(c, th, m, y + gap, view_w, "Permissions");
        if card.added.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, "No new ones: it asks for nothing it did not have before.");
        }
        for p in &card.added {
            y = dotted(c, th, m, y, view_w, th.amber, TEXT_WARN, TextStyle::Bold, &format!("New: {p}"));
        }
        for p in &card.removed {
            y = dotted(c, th, m, y, view_w, th.ok, TEXT_MAIN, TextStyle::Regular, &format!("No longer asks for: {p}"));
        }
        if let Some(o) = &card.from_other {
            y = heading(c, th, m, y + gap, view_w, "Read before you go on");
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, &format!("This version comes from {o}, not the store that installed it (same publisher key)."));
        }
        if !card.warnings.is_empty() {
            y = heading(c, th, m, y + gap, view_w, "Warnings");
            for w in &card.warnings {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, w);
            }
        }
        y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "The old version is kept for one rollback. If the new one fails its check after installing, the old one is put back.");
        y + gap
    }
}

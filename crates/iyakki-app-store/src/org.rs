//! The person's own arrangement of the store (row F-SDK-1563, the old Store screen's titles, tags and groups): an own title for an item ("Rename"), tags ("Tags"), groups ("Group" moves
//! an item to one, "New group" and "Manage groups" make, rename, recolour, fold and delete them), the grouped views of the Installed list, a private star rating with a comment, and
//! Buy for a paid app. Only the person sees any of it; it is kept by the port (one small file per account) and nothing is sent anywhere. Every change is the port's call, and its
//! refusal is the sentence shown.

use iyakki_ui_sdk::listview::swatch_color;
use iyakki_ui_sdk::storex::{ALIAS_LEN, MAX_GROUPS, NAME_LEN};

use super::*;

/// The words of a view of the Installed list.
pub fn view_label(view: &str) -> &'static str {
    match view {
        "groups" => "My groups",
        "category" => "Category",
        "kind" => "Type",
        "source" => "Catalog",
        _ => "Flat",
    }
}

impl StoreApp {
    /// The key of the item whose page is open (`kind:name`), with its real title.
    fn open_item_key(&self) -> Option<(String, String)> {
        match &self.view {
            View::Detail(id) => self.item(id).map(|i| (id.clone(), i.title.clone())),
            View::InstalledItem(key) => self.installed_item(key).map(|i| (i.id(), i.title.clone())),
            _ => None,
        }
    }

    pub(crate) fn open_rename_current(&mut self) {
        let Some((key, real)) = self.open_item_key() else { return };
        let now = self.org.alias_of(&key).unwrap_or("").to_string();
        let f = ModalForm::new(A_FORM, &format!("Rename {real}")).with_submit("Keep this title").with_note(&format!("A title of your own, up to {ALIAS_LEN} characters. Only you see it; leave it empty to use the real one.")).text("Title", &now, &real);
        self.form = Some((FormFor::Title { key }, f));
    }

    pub(crate) fn open_tags_current(&mut self) {
        let Some((key, real)) = self.open_item_key() else { return };
        let now = self.org.tags_of(&key).join(", ");
        let f = ModalForm::new(A_FORM, &format!("Tags of {real}")).with_submit("Keep these tags").with_note("Tags separated by commas. They help you search and filter; only you see them. Leave it empty to take them away.").text("Tags", &now, "work, big-files");
        self.form = Some((FormFor::Tags { key }, f));
    }

    pub(crate) fn open_move_current(&mut self) {
        let Some((key, real)) = self.open_item_key() else { return };
        if self.org.groups.is_empty() {
            self.say("There is no group yet. On the Installed page choose View: My groups, then New group.", false);
            return;
        }
        let mut options: Vec<String> = vec!["No group".into()];
        options.extend(self.org.groups.iter().map(|g| g.name.clone()));
        let at = self.org.group_of(&key).and_then(|g| self.org.groups.iter().position(|x| x.id == g.id)).map_or(0, |i| i + 1);
        let refs: Vec<&str> = options.iter().map(String::as_str).collect();
        let f = ModalForm::new(A_FORM, &format!("Put {real} in a group")).with_submit("Move").choice("Group", &refs, at, "");
        self.form = Some((FormFor::MoveItem { key }, f));
    }

    pub(crate) fn open_new_group(&mut self) {
        let f = ModalForm::new(A_FORM, "New group").with_submit("Make the group").with_note(&format!("A name of up to {NAME_LEN} characters. At most {MAX_GROUPS} groups.")).text("Name", "", "for example Work").required();
        self.form = Some((FormFor::NewGroup, f));
    }

    /// What a form of the arrangement, the rating, the file and the driver asks the port to do. The Ok sentence may be empty (a job was started and says its own words).
    pub(crate) fn submit_more(&mut self, what: &FormFor, form: &ModalForm) -> Result<String, String> {
        match what {
            FormFor::Title { key } => self.port.set_title(key, &form.value(0)),
            FormFor::Tags { key } => self.port.set_tags(key, &form.value(0)),
            FormFor::NewGroup => self.port.create_group(&form.value(0)),
            FormFor::RenameGroup { id } => self.port.rename_group(id, &form.value(0)),
            FormFor::MoveItem { key } => {
                let at = form.choice_of(0);
                let group = if at == 0 { String::new() } else { self.org.groups.get(at - 1).map(|g| g.id.clone()).ok_or("There is no such group.")? };
                self.port.move_item(key, &group)
            }
            FormFor::Comment { key } => {
                let stars = self.rating.as_ref().map_or(0, |r| r.stars);
                let r = self.port.set_rating(key, stars, &form.value(0));
                self.rating = self.port.rating(key);
                r
            }
            FormFor::RestoreData { key } => self.restore_chosen(key, form),
            FormFor::SetupSearch => {
                self.setup_query = form.value(0).trim().to_string();
                self.scroll.to_top();
                Ok(String::new())
            }
            FormFor::SetupLicence { id, folder_ok, routes, option } => self.submit_setup_licence(id, *folder_ok, routes, *option, form),
            FormFor::InstallFile => {
                let path = form.value(0);
                if path.trim().is_empty() {
                    return Err("Give the path of the package file.".into());
                }
                self.start_job(StoreJob::ReviewFile { path, everyone: form.choice_of(1) == 1 }, false);
                Ok(String::new())
            }
            FormFor::DriverFolder { id } => {
                self.start_job(StoreJob::ReviewDriverFolder { id: id.clone(), dir: form.value(0) }, false);
                Ok(String::new())
            }
            FormFor::DriverFile { id } => {
                self.start_job(StoreJob::ReviewDriverFile { id: id.clone(), path: form.value(0), accepted: form.choice_of(1) == 1 }, false);
                Ok(String::new())
            }
            _ => Err("That form is not for this.".into()),
        }
    }

    // ---- Buy

    /// Buy a paid app that is locked: the seller's own checkout page opens in the browser (the shell does it); IYAKKI never handles the payment.
    pub fn buy(&mut self) {
        let Some(it) = self.current().cloned() else { return };
        if it.standing != Standing::Locked {
            self.say("Buying is only for a paid app that is locked. Demo apps are made up and nothing is sold.", false);
            return;
        }
        match self.port.buy_url(&it.kind, &it.name) {
            Ok(url) => {
                self.request = Some(("browser".into(), url));
                self.say("The seller's checkout page is opening in the browser. IYAKKI never sees the payment. When you are given a licence, add it in Settings.", true);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ---- the rating

    /// A star, Comment or Forget on the page of the open item: true when the action was one of those.
    pub(crate) fn rating_action(&mut self, a: u32) -> bool {
        let Some((key, _)) = self.open_item_key() else { return false };
        let stars = self.rating.as_ref().map_or(0, |r| r.stars);
        let comment = self.rating.as_ref().map(|r| r.comment.clone()).unwrap_or_default();
        match a {
            n if (A_STAR + 1..=A_STAR + 5).contains(&n) => {
                // the same number again takes the stars away
                let want = (n - A_STAR) as u8;
                let r = self.port.set_rating(&key, if want == stars { 0 } else { want }, &comment);
                self.rating = self.port.rating(&key);
                match r {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
                true
            }
            A_RATE_COMMENT => {
                let f = ModalForm::new(A_FORM, "Your comment").with_submit("Keep it").with_note("Private: it stays on this computer and reaches nobody. Do not write a password or a key here.").text("Comment", &comment, "what you think of it");
                self.form = Some((FormFor::Comment { key }, f));
                true
            }
            A_RATE_FORGET => {
                match self.port.forget_rating(&key) {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
                self.rating = self.port.rating(&key);
                true
            }
            _ => false,
        }
    }

    /// "Yours": the title, tags and group the person gave an item, and the rating with its buttons. Returns the next `y`.
    pub(crate) fn draw_mine(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, key: &str) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = heading(c, th, m, y, w, "Yours");
        let lines = [("Your title", self.org.alias_of(key).unwrap_or("").to_string()), ("Tags", self.org.tags_of(key).iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")), ("Group", self.org.group_of(key).map(|g| g.name.clone()).unwrap_or_default())];
        let any = lines.iter().any(|(_, v)| !v.is_empty());
        for (k, v) in &lines {
            if !v.is_empty() {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{k}: {v}"));
            }
        }
        if !any {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "No title, tags or group of your own yet: Rename, Tags and Group at the top set them. Only you see them.");
        }
        let stars = self.rating.as_ref().map_or(0, |r| r.stars);
        y = heading(c, th, m, y + gap, w, "Your rating");
        let words: Vec<String> = (1..=5u8).map(|n| if n == 1 { "1 star".to_string() } else { format!("{n} stars") }).collect();
        let mut specs: Vec<ButtonSpec> = words.iter().enumerate().map(|(i, w)| ButtonSpec::new(w, A_STAR + i as u32 + 1, i as u8 + 1 == stars)).collect();
        specs.push(ButtonSpec::new("Comment", A_RATE_COMMENT, false));
        if self.rating.is_some() {
            specs.push(ButtonSpec::new("Forget my rating", A_RATE_FORGET, false));
        }
        y = widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &specs).bottom + gap;
        if let Some(r) = &self.rating {
            if !r.comment.is_empty() {
                y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("Your comment: {}", r.comment));
            }
        }
        para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Private: it stays on this computer and reaches nobody.")
    }

    // ---- the group manager

    pub(crate) fn groups_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => {
                self.go_browse();
                self.load();
            }
            UiEvent::Key(UiKey::Char('n')) | UiEvent::Action(A_NEW_GROUP) => self.open_new_group(),
            UiEvent::Action(a) if (A_GRP_RENAME..A_GRP_RENAME + MAX_GROUPS as u32).contains(a) => {
                let Some(g) = self.org.groups.get((*a - A_GRP_RENAME) as usize).cloned() else { return Flow::Stay };
                let f = ModalForm::new(A_FORM, &format!("Rename {}", g.name)).with_submit("Rename").text("Name", &g.name, "a name").required();
                self.form = Some((FormFor::RenameGroup { id: g.id }, f));
            }
            UiEvent::Action(a) if (A_GRP_COLOUR..A_GRP_COLOUR + MAX_GROUPS as u32).contains(a) => {
                if let Some(g) = self.org.groups.get((*a - A_GRP_COLOUR) as usize).cloned() {
                    let r = self.port.recolour_group(&g.id);
                    self.load();
                    match r {
                        Ok(m) => {
                            let now = self.org.groups.iter().find(|x| x.id == g.id).map(|x| colour_name(x.colour));
                            self.say(now.map_or(m, |c| format!("{} is now {c}.", g.name)), true);
                        }
                        Err(e) => self.say(e, false),
                    }
                }
            }
            UiEvent::Action(a) if (A_GRP_FOLD..A_GRP_FOLD + MAX_GROUPS as u32).contains(a) => {
                if let Some(g) = self.org.groups.get((*a - A_GRP_FOLD) as usize).cloned() {
                    match self.port.toggle_group(&g.id) {
                        Ok(folded) => self.say(format!("{} is {}.", g.name, if folded { "folded" } else { "open" }), true),
                        Err(e) => self.say(e, false),
                    }
                    self.load();
                }
            }
            UiEvent::Action(a) if (A_GRP_DELETE..A_GRP_DELETE + MAX_GROUPS as u32).contains(a) => {
                if let Some(g) = self.org.groups.get((*a - A_GRP_DELETE) as usize).cloned() {
                    let text = format!("Delete the group \"{}\"? Its items stay installed and become ungrouped.", g.name);
                    self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Delete {}?", g.name), &text, "Delete", true));
                    self.confirm = Some(Ask::DeleteGroup { id: g.id });
                }
            }
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    pub(crate) fn delete_group_now(&mut self, id: &str) {
        match self.port.delete_group(id) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The word for a group's colour, so the colour is not only a mark (a person who cannot tell the marks apart reads it).
    pub(crate) fn colour_words(&self, id: &str) -> String {
        self.org.groups.iter().find(|g| g.id == id).map(|g| colour_name(g.colour)).unwrap_or_default()
    }

    pub(crate) fn draw_groups(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        if self.org.groups.is_empty() {
            return para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "There is no group yet. New group makes one.") + gap;
        }
        let dot = m.gap(Space::Md);
        for (i, g) in self.org.groups.iter().enumerate().take(MAX_GROUPS) {
            let size = m.size(TypeRole::Body);
            c.rrect(Rect::new(0.0, y + (m.leading(size) - dot) / 2.0, dot, dot), dot / 2.0, swatch_color(th, g.colour + 1));
            let name = format!("{} ({}){}", g.name, colour_name(g.colour), if g.collapsed { " (folded)" } else { "" });
            let t = fit(c, size, &name, TextStyle::Bold, (view_w - dot - gap).max(0.0));
            c.text(dot + gap, y, size, th.text, &t, TextStyle::Bold);
            y += m.leading(size) + gap;
            let rename = format!("Rename {}", g.name);
            let colour = format!("Colour of {}", g.name);
            let fold = format!("{} {}", if g.collapsed { "Open" } else { "Fold" }, g.name);
            let delete = format!("Delete {}", g.name);
            let specs = [
                ButtonSpec::new(&rename, A_GRP_RENAME + i as u32, false),
                ButtonSpec::new(&colour, A_GRP_COLOUR + i as u32, false),
                ButtonSpec::new(&fold, A_GRP_FOLD + i as u32, false),
                ButtonSpec { danger: true, ..ButtonSpec::new(&delete, A_GRP_DELETE + i as u32, false) },
            ];
            y = widgets::button_flow(c, th, m, Rect::new(0.0, y, view_w, 0.0), &specs).bottom + m.gap(Space::Md);
        }
        y
    }
}

/// The names of a group's eight colours, in the order of the look's swatches (the look decides the exact shade).
pub(crate) fn colour_name(i: u8) -> String {
    ["accent", "green", "amber", "red", "cyan", "magenta", "plain", "grey"][(i % 8) as usize].to_string()
}

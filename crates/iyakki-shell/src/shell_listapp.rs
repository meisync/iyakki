//! The shell's side of a client's display-list mode (F-SDK-29, D-CLIENT-PROTO-DISPLAYLIST): a client that negotiated `display.list` asks for an
//! SDK app by name, the shell makes that app's own tile for the signed-in person (never the tile on the shell's screen), hands the client its
//! frames as display list text and applies the client's input lines. Everything goes through the same checks as opening the app on the machine:
//! the person's role (`allows_app`), the cloud mode's hidden apps and the audit log. An app that is not written against the UI SDK is never
//! made here: the set is fixed (`LIST_APPS`).

use super::*;

/// The apps a client may open in display-list mode: the SDK apps of the shell (their tiles implement `App::list_frame` and `App::list_apply`).
pub const LIST_APPS: [PApp; 2] = [PApp::Sample, PApp::Markdown];

/// Why a request of display-list mode was refused; `code` is the stable word of the client protocol's `app_err`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListError {
    pub code: &'static str,
    pub message: String,
}

/// The name a client opens to be shown the person's Home (F-MOB-24, EXPERIMENTAL): the tiles of the computer's own Home, in its groups and
/// order, drawn by the SDK app `iyakki-app-launcher`. It is not one of the apps of the computer and has no tile there.
pub const HOME_APP: &str = "home";

/// What opening a tile from a client's Home came to.
pub(super) enum HomeOpen {
    /// An SDK app: its own tile for this client, the app and its first frame.
    List(Box<dyn App>, PApp, String),
    /// An app that has no display list: it was opened on the person's session screen, which the client shows as a picture.
    Picture,
    /// Not opened; the sentence says why.
    Refused(String),
}

fn refuse<T>(code: &'static str, message: &str) -> Result<T, ListError> {
    Err(ListError { code, message: message.into() })
}

impl Shell {
    /// Make the SDK app `id` for this person at a pane of `w` by `h` logical units and return its first frame. One app at a time: a second
    /// open replaces the first (the first is closed and audited).
    pub fn list_app_open(&mut self, id: &str, w: u32, h: u32) -> Result<String, ListError> {
        let Some(cx) = self.cx() else { return refuse("denied", "sign in first") };
        if id == HOME_APP {
            if !(100..=4096).contains(&w) || !(100..=4096).contains(&h) {
                return refuse("bad_request", "the pane must be 100 to 4096 units each way");
            }
            self.list_app_close();
            let mut home = crate::apps::client_home::ClientHome::new(self.client_home_data(), w as f32, h as f32);
            let first = home.frame();
            self.env.audit.record(&cx.session.user, "client.home.open", "");
            self.list_home = Some(home);
            return Ok(first);
        }
        let Some(app) = LIST_APPS.iter().copied().find(|a| a.id() == id) else { return refuse("not_found", "that app cannot be shown in a client") };
        if self.cloud.hides_app(app) || !cx.session.policy.allows_app(app) {
            self.env.audit.record(&cx.session.user, "client.app.denied", app.id());
            return refuse("denied", &format!("your role ({}) cannot open {}", cx.session.role.name(), app.id().to_uppercase()));
        }
        if !(100..=4096).contains(&w) || !(100..=4096).contains(&h) {
            return refuse("bad_request", "the pane must be 100 to 4096 units each way");
        }
        self.list_app_close();
        let mut cx = cx;
        cx.os = self.osguard.os_for(app.id(), &cx.session.user);
        let mut tile: Box<dyn App> = match app {
            PApp::Sample => Box::new(crate::apps::sample::SampleTile::new()),
            _ => Box::new(crate::apps::markdown::MarkdownTile::new()),
        };
        let Some(first) = tile.list_frame(w as f32, h as f32, &cx) else { return refuse("unsupported", "that app has no display list") };
        self.env.audit.record(&cx.session.user, "client.app.open", app.id());
        self.list_app = Some((tile, app));
        Ok(first)
    }

    /// Apply a batch of input lines to the open app: the next frame and whether the person left the app (it is closed then).
    pub fn list_app_input(&mut self, batch: &str) -> Result<(String, bool), ListError> {
        let Some(cx) = self.cx() else { return refuse("denied", "sign in first") };
        if self.list_home.is_some() && self.list_app.is_none() {
            return self.client_home_input(batch);
        }
        let Some((tile, app)) = self.list_app.as_mut() else { return refuse("not_open", "no app is open") };
        let mut cx = cx;
        cx.os = self.osguard.os_for(app.id(), &cx.session.user);
        let Some(r) = tile.list_apply(batch, &cx) else { return refuse("unsupported", "that app has no display list") };
        match r {
            Ok((frame, left)) => {
                if left {
                    self.close_list_tile();
                    // an app opened from the client's Home: leaving it comes back to Home, with the list read again (a badge may have changed)
                    if self.list_home.is_some() {
                        let data = self.client_home_data();
                        if let Some(home) = self.list_home.as_mut() {
                            home.set_data(data);
                            return Ok((home.frame(), false));
                        }
                    }
                }
                Ok((frame, left))
            }
            Err(e) => Err(ListError { code: "bad_request", message: e }),
        }
    }

    /// Close the open app, if any, and the client's Home with it. True when there was one of them.
    pub fn list_app_close(&mut self) -> bool {
        let tile = self.close_list_tile();
        let home = self.list_home.take().is_some();
        if home {
            let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
            self.env.audit.record(&user, "client.home.close", "");
        }
        tile || home
    }

    /// Close the app's own tile (not the Home it may have been opened from). True when there was one.
    fn close_list_tile(&mut self) -> bool {
        let Some((_, app)) = self.list_app.take() else { return false };
        let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
        self.env.audit.record(&user, "client.app.close", app.id());
        true
    }

    /// What the client opened in display-list mode: `home` while its Home is open (also while an app opened from Home is shown), else the app's id.
    pub fn list_app_id(&self) -> Option<&'static str> {
        if self.list_home.is_some() {
            return Some(HOME_APP);
        }
        self.list_app.as_ref().map(|(_, a)| a.id())
    }

    /// The id of the app shown from the client's Home (none while Home itself is shown).
    pub fn list_app_inner(&self) -> Option<&'static str> {
        self.list_home.as_ref().and(self.list_app.as_ref()).map(|(_, a)| a.id())
    }
}

// ------------------------------------------------------------------------------------------------------------------ the client's Home (F-MOB-24)

impl Shell {
    /// The signed-in person's Home as data: the groups they see on the computer, each with its tiles in their order (`groups`, `tile_gid`,
    /// `app_gid` and the saved order, the same functions the computer's own Home draws from, so there is one list), each tile with the count
    /// its app reports as waiting (`app_state`, which is where the AI IDE's inbox arrives). SETTINGS has no place on the computer's grid (it
    /// is on the top bar there); a client has no top bar, so it closes the Devices & System group.
    pub(crate) fn client_home_data(&self) -> crate::apps::client_home::HomeData {
        use crate::apps::client_home::{HomeData, HomeGroup, HomeTile};
        let visible = self.visible_tiles();
        let sys = |t: &'static Tile| {
            let (state, count) = self.app_state(t.app, true, false);
            HomeTile {
                key: iyakki_shared::layout::sys_key(t.label),
                label: t.label.to_string(),
                // the SDK's icon names are the shell's icon names in lower case; one the SDK does not have is drawn as the label's first letter
                icon: format!("{:?}", t.icon).to_ascii_lowercase(),
                accent: t.accent,
                badge: if matches!(state, iyakki_uikit::appicon::AppState::Attention) { count.max(1).min(u32::MAX as usize) as u32 } else { 0 },
                line: self.status_of(t.app).map(|s| s.line.clone()).unwrap_or_default(),
            }
        };
        let mut groups: Vec<HomeGroup> = Vec::new();
        for g in self.groups() {
            let mut items: Vec<LItem> = visible.iter().copied().filter(|t| self.tile_gid(t) == g.id).map(LItem::Sys).collect();
            items.extend(self.custom.iter().filter(|e| self.app_gid(e) == g.id).cloned().map(|e| LItem::App(Box::new(e))));
            if self.layout.order.contains_key(&g.id) {
                let keys: Vec<String> = items.iter().map(layout_impl::item_key).collect();
                let order = self.layout.ordered(&g.id, keys);
                items.sort_by_key(|it| order.iter().position(|k| *k == layout_impl::item_key(it)));
            }
            let tiles = items
                .iter()
                .filter_map(|it| match it {
                    LItem::Sys(t) => Some(sys(t)),
                    LItem::App(e) => Some(HomeTile { key: iyakki_shared::layout::app_key(&e.name), label: if e.title.is_empty() { e.name.clone() } else { e.title.clone() }, ..HomeTile::default() }),
                    LItem::Empty => None,
                })
                .collect();
            groups.push(HomeGroup { id: g.id.clone(), label: g.name.clone(), tiles });
        }
        let may_settings = self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Settings)) && !self.cloud.hides_app(PApp::Settings);
        if let Some(t) = TILES.iter().find(|t| t.app == PApp::Settings).filter(|_| may_settings) {
            let system = Group::System;
            match groups.iter_mut().find(|g| g.id == system.id()) {
                Some(g) => g.tiles.push(sys(t)),
                None => groups.push(HomeGroup { id: system.id().to_string(), label: system.label().to_string(), tiles: vec![sys(t)] }),
            }
        }
        HomeData { machine: iyakki_shared::devname::label(self.env.data_dir()), groups }
    }

    /// Input for the client's Home while Home itself is shown: the next frame, or the first frame of the app the person tapped.
    fn client_home_input(&mut self, batch: &str) -> Result<(String, bool), ListError> {
        let Some(home) = self.list_home.as_mut() else { return refuse("not_open", "no app is open") };
        let (frame, left) = home.apply(batch).map_err(|e| ListError { code: "bad_request", message: e })?;
        if left {
            self.list_app_close();
            return Ok((frame, true));
        }
        let Some(key) = home.take_open() else { return Ok((frame, false)) };
        let (w, h) = home.size();
        match self.client_home_open(&key, w, h) {
            HomeOpen::List(tile, app, first) => {
                self.list_app = Some((tile, app));
                Ok((first, false))
            }
            HomeOpen::Picture => {
                // the app is on the person's session screen now: the client leaves display-list mode and shows that picture
                self.list_app_close();
                Ok((frame, true))
            }
            HomeOpen::Refused(sentence) => {
                let Some(home) = self.list_home.as_mut() else { return refuse("not_open", "no app is open") };
                home.say(&sentence);
                Ok((home.frame(), false))
            }
        }
    }

    /// Open the tile `key` of the person's Home for a client, with the checks of opening it on the computer: it must be one of the tiles
    /// their Home shows, their role must allow the app, and the cloud mode must not hide it; every outcome is audited. An app written on the
    /// UI SDK is made as its own tile for this client (display list); any other app is opened on the person's session screen.
    pub(super) fn client_home_open(&mut self, key: &str, w: f32, h: f32) -> HomeOpen {
        let Some(cx) = self.cx() else { return HomeOpen::Refused("Sign in first.".into()) };
        let user = cx.session.user.clone();
        if !self.client_home_data().groups.iter().flat_map(|g| &g.tiles).any(|t| t.key == key) {
            self.env.audit.record(&user, "client.app.denied", "not a tile of this Home");
            return HomeOpen::Refused("That app is not on your Home.".into());
        }
        let Some(t) = TILES.iter().find(|t| iyakki_shared::layout::sys_key(t.label) == key) else {
            return HomeOpen::Refused("Apps from the Store cannot be shown here yet. Open it on the computer.".into());
        };
        let app = t.app;
        if self.cloud.hides_app(app) || !cx.session.policy.allows_app(app) {
            self.env.audit.record(&user, "client.app.denied", app.id());
            return HomeOpen::Refused(format!("Your role ({}) cannot open {}.", cx.session.role.name(), t.label));
        }
        let mut cx = cx;
        cx.os = self.osguard.os_for(app.id(), &user);
        // the same tile the computer's own screen would get (`make_tile`); one written on the UI SDK has a display list, any other has none
        let mut tile = self.make_tile(app, &cx);
        if let Some(first) = tile.list_frame(w, h, &cx) {
            self.env.audit.record(&user, "client.app.open", app.id());
            return HomeOpen::List(tile, app, first);
        }
        drop(tile);
        self.env.audit.record(&user, "client.home.picture", app.id());
        self.open(app);
        HomeOpen::Picture
    }
}

// ------------------------------------------------------------------------------------------------------------------ files for a client (F-CLIENT-01)

impl Shell {
    fn client_user(&self) -> Result<String, String> {
        self.session.as_ref().map(|s| s.user.clone()).ok_or_else(|| "sign in first".to_string())
    }

    /// A folder of the signed-in person's home, through the core's files facet (the checks of the facet apply: nothing outside the home, no links, no hidden names).
    pub fn client_files_list(&mut self, dir: &str) -> Result<iyakki_core_api::Listing, String> {
        let user = self.client_user()?;
        self.core.files().list(&user, dir)
    }

    /// The bytes of one file of the home (the facet's limit is 8 MB), audited by name.
    pub fn client_files_read(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let user = self.client_user()?;
        let b = self.core.files().read_bytes(&user, path, iyakki_core_api::files::MAX_UPLOAD)?;
        self.env.audit.record(&user, "client.file.read", &format!("{} ({} bytes)", path, b.len()));
        Ok(b)
    }

    /// Save a file a client sent, through the core's change book: the facet asks (`change`) and the answer is the person's yes on the machine's
    /// card that came before (`decide`). Both steps are audited by the core.
    pub fn client_files_save(&mut self, path: &str, bytes: Vec<u8>) -> Result<String, String> {
        let user = self.client_user()?;
        let ask = self.core.files().change(&user, &iyakki_core_api::FileChange::SaveBytes { path: path.to_string(), bytes })?;
        self.core.files().decide(&user, &ask.call, true)
    }
}

// ------------------------------------------------------------------------------------------------------------------ the Mobile view's calls (F-MOB-48)

impl Shell {
    /// Answer one port call of an SDK app that runs ON a client device (the Mobile view, D-MOBILE-60). `device` and `scopes` come from the
    /// client session, which authenticated the device and read its scopes from the broker; the call's own scope is checked here before the
    /// core is asked, as the signed-in person and nobody else. Audited by the call's name, the run and the device: never a message's words.
    pub fn client_port_call(&mut self, device: &str, scopes: &str, line: &str) -> Result<String, String> {
        let user = self.client_user()?;
        let Some(cx) = self.cx() else { return Err("sign in first".into()) };
        let dev: String = device.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
        let audit = &self.env.audit;
        Ok(crate::apps::mobile_view::port_call(&cx, &user, scopes, line, &mut |action, detail| audit.record(&user, action, &format!("{detail} device {dev}"))))
    }
}

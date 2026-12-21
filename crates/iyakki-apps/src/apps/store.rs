//! STORE: the tile itself lives in the `iyakki-tile-store` crate (it does not depend on the agent, the core API or the shared crate). This file is
//! the shell's side of it: the adapter that makes the tile an `App` of the shell over the real port in `store_port.rs` (the session, the audit log,
//! the store engine, the quick-install facet, the drivers, the core), and the tests that need the real services (`AppCx`, `Services`).
//! The item table of the Setup tab is a process-wide table set once (the first call wins; D-AP2-05).

use super::store_port::{install_table, CxPort};
use iyakki_tile_store::Flow as TileFlow;



pub use iyakki_tile_store::store::*;
pub(crate) use super::store_port::store_of;

#[path = "store_setup.rs"]
pub mod setup;


/// The Store as an app of the shell.
pub struct StoreApp {
    tile: StoreTile,
}

impl StoreApp {
    pub fn new(acx: &super::AppCx) -> StoreApp {
        install_table();
        StoreApp { tile: StoreTile::with_port(&CxPort(acx)) }
    }
}

impl std::ops::Deref for StoreApp {
    type Target = StoreTile;
    fn deref(&self) -> &StoreTile {
        &self.tile
    }
}

impl std::ops::DerefMut for StoreApp {
    fn deref_mut(&mut self) -> &mut StoreTile {
        &mut self.tile
    }
}

impl super::App for StoreApp {
    fn dialog_title(&self) -> Option<String> {
        self.tile.dialog_title()
    }
    fn title(&self) -> &'static str {
        self.tile.title()
    }
    fn icon(&self) -> crate::gfx::Icon {
        self.tile.icon()
    }
    fn accent(&self) -> [u8; 4] {
        self.tile.accent()
    }
    fn hint(&self) -> String {
        self.tile.hint()
    }
    fn help(&self) -> Vec<String> {
        self.tile.help()
    }
    fn take_request(&mut self) -> Option<(String, String)> {
        self.tile.take_request()
    }
    fn take_host_save(&mut self) -> Option<(String, Vec<u8>)> {
        self.tile.take_host_save()
    }
    fn open_item(&mut self, item: &str, acx: &super::AppCx) {
        self.tile.open_item(item, &CxPort(acx));
    }
    /// KI-3947: the Installed search field has the focus (after `/` or a click): the keys are text and the shell may show its on-screen keyboard.
    fn wants_keyboard(&self) -> bool {
        self.tile.search_has_focus()
    }
    fn wants_redraw(&mut self) -> bool {
        self.tile.wants_redraw()
    }
    fn handle(&mut self, ev: &crate::ui::Event, acx: &super::AppCx) -> super::Flow {
        match self.tile.on_event(ev, &CxPort(acx)) {
            TileFlow::Stay => super::Flow::Stay,
            TileFlow::Back => super::Flow::Back,
        }
    }
    fn render(&mut self, g: &mut crate::gfx::Gfx, area: crate::ui::R, s: f32, acx: &super::AppCx, tick: u64) {
        self.tile.draw(g, area, s, &CxPort(acx), tick);
    }
}

#[cfg(test)]
#[path = "store_drivers_tests.rs"]
mod drivers_tests;
#[cfg(test)]
#[allow(unused_imports)]
use super::{App, AppCx, Flow};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_tile_store::store::manage::{Drag, EditState, MenuState, Press, RemoveUi, TagsState, View, Zone};
#[cfg(test)]
#[allow(unused_imports)]
use crate::safeclamp::SafeClamp;
#[cfg(test)]
#[allow(unused_imports)]
use std::collections::HashSet;
#[cfg(test)]
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_catalog::{Fetch, Loaded, Origin};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_catalog::{SourceKind};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_install::Review;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_install::{Actor, Confirm};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_installed::{self as inst, Entry as IEntry, Sort, Status, Type as IType};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_lifecycle::{Ctx, Life, Report, UpdatePlan};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_organize::Org;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_trust::Level;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_store_model::store_core::{Filter, Item, PriceFilter, Refresh, State};
#[cfg(test)]
#[allow(unused_imports)]
use super::chatpic::PicCache;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_tile_store::store_drivers::{self as drv, Out as DOut};
#[cfg(test)]
#[allow(unused_imports)]
use super::widgets::{render_confirm, Form, FormEvent};
#[cfg(test)]
#[allow(unused_imports)]
use crate::fx;
#[cfg(test)]
#[allow(unused_imports)]
use crate::gfx::{rgb, Face, Gfx, Icon};
#[cfg(test)]
#[allow(unused_imports)]
use crate::ui::{clipboard, Event, Key, TextField, DIM, ERR, MUTED, OK, R, TEXT};
#[cfg(test)]
#[allow(unused_imports)]
use super::{blink, ScrollLog};
#[cfg(test)]
#[allow(unused_imports)]
use super::store_port::StorePort;


#[cfg(test)]
mod tests {
    use iyakki_agent::facets_h::RealServices as _;
    use iyakki_agent::store::Store;
    mod manage_tests;

    use super::*;
    use crate::apps::tests::{cx_with_admin_store, services_in, temp_dir, Offline};
    use iyakki_store_model::pkg::{public_key_hex};
    use iyakki_agent::pkg::{new_signing_key};
    use iyakki_store_model::store_catalog::{sha256_hex, Catalog, Entry};
    use iyakki_store_model::store_manifest::{Meta, PriceModel, Pricing, Publisher};
    use iyakki_sec::policy::Role;
    use std::collections::HashMap;

    pub(super) fn cx(tag: &str, role: Role) -> AppCx {
        let mut cx = cx_with_admin_store(tag);
        let d = temp_dir(&format!("{tag}-svc"));
        cx.services = services_in(&d, Arc::new(Offline));
        cx.session.role = role;
        cx.session.policy = role.template();
        if role != Role::Admin {
            cx.session.user = "alice".into();
        }
        cx
    }

    /// An address book that answers from a table and remembers which thread asked.
    #[derive(Default)]
    struct Table {
        files: Mutex<HashMap<String, Vec<u8>>>,
        threads: Mutex<Vec<std::thread::ThreadId>>,
        requested: Mutex<Vec<String>>,
    }

    impl Fetch for Table {
        fn get(&self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
            self.threads.lock().unwrap().push(std::thread::current().id());
            self.requested.lock().unwrap().push(url.to_string());
            self.files.lock().unwrap().get(url).cloned().ok_or_else(|| format!("could not reach {url}: offline"))
        }
    }

    fn key(a: &mut StoreApp, cx: &AppCx, k: Key) {
        a.handle(&Event::Key(k), cx);
    }

    #[test]
    fn a_question_over_the_store_is_announced_by_its_own_words() {
        let cx = cx("dlgtitle", Role::Admin);
        let mut a = StoreApp::new(&cx);
        assert_eq!(a.dialog_title(), None, "no dialog while browsing");
        a.mode = Mode::Confirm(Ask::Reboot);
        assert_eq!(a.dialog_title().as_deref(), Some("Restart this machine now?"));
        a.mode = Mode::Confirm(Ask::DeleteTag("work".into(), 3));
        assert_eq!(a.dialog_title().as_deref(), Some("Delete the tag work?"));
        a.mode = Mode::Confirm(Ask::Remove { kind: "skill".into(), name: "n".into(), scope: iyakki_store_model::skills::Scope::Shared, title: "Notes".into() });
        assert_eq!(a.dialog_title().as_deref(), Some("Remove Notes?"));
        a.mode = Mode::Detail;
        assert_eq!(a.dialog_title(), None);
    }

    fn typed(a: &mut StoreApp, cx: &AppCx, s: &str) {
        for c in s.chars() {
            key(a, cx, Key::Char(c));
        }
    }

    fn draw(a: &mut StoreApp, cx: &AppCx, w: u32, h: u32) -> Gfx {
        let s = crate::ui::scale_for(w, h);
        let mut g = Gfx::new(w, h);
        g.clear(rgb(9, 11, 20));
        let hh = 46.0 * s;
        a.render(&mut g, R::new(0.0, hh, w as f32, h as f32 - hh), s, cx, 3);
        g
    }

    const SIZES: [(u32, u32); 4] = [(1280, 720), (1920, 1080), (1024, 600), (800, 480)];

    fn wait_job(a: &mut StoreApp, cx: &AppCx) {
        let __wall = std::time::Instant::now();
        while __wall.elapsed() < std::time::Duration::from_secs(30) {
            a.apply_job(&CxPort(cx));
            if a.job.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the job did not finish");
    }

    /// Open the page of the app with this id (from the full list).
    fn open_page(a: &mut StoreApp, cx: &AppCx, id: &str) {
        a.switch(Section::Discover);
        a.filter = Filter::default();
        a.query.clear();
        let ordinal = a.discover_rows().iter().filter_map(|r| if let Row::Item(i) = r { Some(*i) } else { None }).collect::<Vec<_>>().iter().rposition(|i| a.items[*i].entry.id == id).unwrap_or_else(|| panic!("{id} is listed"));
        a.sel[0] = ordinal;
        key(a, cx, Key::Enter);
        assert!(matches!(a.mode, Mode::Detail) && a.current().unwrap().entry.id == id, "{id} opens its page");
    }

    /// Show the catalog (Discover and Publishers): off by default.
    fn cat_on(a: &mut StoreApp, cx: &AppCx) {
        a.store.set_catalog_enabled(&Actor::system(), true).unwrap();
        a.reload(&CxPort(cx));
        a.switch(Section::Discover);
    }

    fn all_inside(g: &Gfx, w: u32, h: u32, what: &str) {
        for hit in &g.hits {
            let r = hit.rect;
            assert!(r.x >= -1.0 && r.y >= -1.0 && r.x + r.w <= w as f32 + 1.0 && r.y + r.h <= h as f32 + 1.0, "{what} at {w}x{h}: {} sticks out {r:?}", hit.label);
        }
    }

    fn no_overlap(g: &Gfx, w: u32, h: u32, pred: impl Fn(&Event) -> bool, what: &str) {
        let rs: Vec<R> = g.hits.iter().filter(|h| pred(&h.ev)).map(|h| h.rect).collect();
        for (i, a) in rs.iter().enumerate() {
            for b in &rs[i + 1..] {
                let apart = a.y + a.h <= b.y + 0.5 || b.y + b.h <= a.y + 0.5 || a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5;
                assert!(apart, "{what} at {w}x{h}: {a:?} overlaps {b:?}");
            }
        }
    }

    fn signed_skill(name: &str, version: &str, k: &iyakki_agent::pkg::SigningKey, meta: &Meta) -> String {
        let md = format!("---\nname: {name}\ndescription: {name} helper\ntriggers: {name}\n---\nDo the {name} thing.\n");
        let t = iyakki_agent::pkg::build_skill(&md, version, "MIT", Some(k)).unwrap();
        iyakki_agent::pkg::resign(&t, Some(&meta.to_json()), None, k).unwrap()
    }

    fn pub_meta(title: &str, pricing: Pricing) -> Meta {
        Meta { title: title.into(), summary: format!("{title} for the tests"), publisher: Publisher { id: "acme".into(), name: "Acme Ltd".into(), url: "https://acme.example".into() }, pricing, categories: vec!["work".into()], ..Default::default() }
    }

    /// A folder catalog (like a USB stick) holding the given packages.
    fn stick(tag: &str, pkgs: &[(&str, &str, &Meta, &iyakki_agent::pkg::SigningKey)]) -> std::path::PathBuf {
        let d = temp_dir(tag).join("iyakki-store");
        std::fs::create_dir_all(d.join("packages")).unwrap();
        let mut entries = vec![];
        for (name, version, meta, k) in pkgs {
            let text = signed_skill(name, version, k, meta);
            std::fs::write(d.join(format!("packages/{name}.iyp")), &text).unwrap();
            entries.push(Entry { id: name.to_string(), kind: "skill".into(), name: name.to_string(), version: version.to_string(), license: "MIT".into(), size: text.len() as u64, sha256: sha256_hex(text.as_bytes()), url: format!("packages/{name}.iyp"), signer: public_key_hex(k), added: 1_800_000_000, meta: (*meta).clone(), ..Default::default() });
        }
        let c = Catalog { v: 1, id: "usb-stick".into(), name: "Test stick".into(), serial: 1, entries, ..Default::default() };
        std::fs::write(d.join("catalog.json"), c.to_json()).unwrap();
        d
    }

    fn add_folder(a: &mut StoreApp, cx: &AppCx, dir: &std::path::Path) {
        a.switch(Section::Settings);
        key(a, cx, Key::Char('f'));
        assert!(matches!(a.mode, Mode::Form(..)));
        typed(a, cx, "Stick");
        key(a, cx, Key::Tab);
        for _ in 0..8 {
            key(a, cx, Key::Backspace);
        }
        typed(a, cx, &dir.display().to_string());
        key(a, cx, Key::Enter);
        assert!(matches!(a.mode, Mode::Browse), "{:?}", a.status_text());
    }

    #[test]
    fn rows_and_filter_chips_never_overlap_each_other() {
        let cx = cx("st-rows", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            assert!(g.hits.iter().filter(|h| matches!(h.ev, Event::Row(_))).count() >= 2, "{w}x{h}");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_)), "rows");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_) | Event::Tab(200..=204) | Event::Focus(_)), "rows, chips and the search box");
            a.filter.category = Some("languages".into());
            a.filter.level = Some(Level::Official);
            let g = draw(&mut a, &cx, w, h);
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_) | Event::Tab(200..=204) | Event::Focus(_)), "rows, chips and the search box when filtered");
            a.filter = Filter::default();
        }
    }

    #[test]
    fn search_filters_and_keys_narrow_the_list_and_escape_clears_them() {
        let cx = cx("st-search", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        let all = a.filtered().len();
        key(&mut a, &cx, Key::Char('/'));
        assert!(a.searching);
        typed(&mut a, &cx, "rust");
        assert_eq!(a.items[a.filtered()[0]].entry.id, "lang-rust", "the best match comes first");
        assert!(a.filtered().len() < all / 4);
        draw(&mut a, &cx, 1280, 720);
        key(&mut a, &cx, Key::Enter);
        assert!(!a.searching && a.filtering());
        key(&mut a, &cx, Key::Esc);
        assert!(!a.filtering() && a.filtered().len() == all, "Esc clears the search");
        key(&mut a, &cx, Key::Char('f'));
        assert_eq!(a.filter.price, PriceFilter::Free);
        key(&mut a, &cx, Key::Char('f'));
        assert_eq!(a.filter.price, PriceFilter::Paid);
        assert_eq!(a.filtered().len(), 3, "the three made-up paid apps");
        a.handle(&Event::Tab(200), &cx);
        assert_eq!(a.filter.price, PriceFilter::All);
        key(&mut a, &cx, Key::Char('t'));
        assert_eq!(a.filter.level, Some(Level::Official));
        assert!(a.filtered().iter().all(|i| a.items[*i].verdict.level == Level::Official));
        for _ in 0..3 {
            key(&mut a, &cx, Key::Char('t'));
        }
        assert_eq!(a.filter.level, Some(Level::Community));
        assert_eq!(a.filtered().len(), 3);
        draw(&mut a, &cx, 800, 480);
        key(&mut a, &cx, Key::Esc);
        key(&mut a, &cx, Key::Char('k'));
        assert_eq!(a.filter.kind.as_deref(), Some("skill"));
        assert!(a.filtered().iter().all(|i| a.items[*i].entry.kind == "skill"));
        key(&mut a, &cx, Key::Char('g'));
        assert!(a.filter.category.is_some());
        a.handle(&Event::Tab(204), &cx);
        assert!(!a.filtering());
        key(&mut a, &cx, Key::Char('/'));
        typed(&mut a, &cx, "qqqqq");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(!g.hits.iter().any(|h| matches!(h.ev, Event::Row(_))), "an empty result shows the empty state");
        assert!(a.help().len() > 5 && a.hint().contains("search"));
    }

    #[test]
    fn the_caret_belongs_to_one_field_at_a_time_and_typing_goes_to_the_owner() {
        let cx = cx("st-caret", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        key(&mut a, &cx, Key::Char('/'));
        assert!(a.searching);
        a.switch(Section::Settings);
        assert!(!a.searching, "leaving the page gives the keyboard back");
        key(&mut a, &cx, Key::Char('a'));
        assert!(matches!(a.mode, Mode::Form(..)) && !a.searching);
        typed(&mut a, &cx, "xx");
        assert!(a.query.value.is_empty(), "typing goes to the dialog, not the search box");
        key(&mut a, &cx, Key::Esc);
        assert!(matches!(a.mode, Mode::Browse));
        // a click on the box claims the keyboard, the review dialog releases it
        a.switch(Section::Discover);
        a.handle(&Event::FocusAt(SEARCH_ID, 4.0), &cx);
        assert!(a.searching);
        open_page(&mut a, &cx, "lang-rust");
        assert!(!a.searching, "an app's page has no search box");
    }

    #[test]
    fn an_app_page_shows_the_badge_publisher_price_permissions_and_the_right_buttons() {
        let cx = cx("st-detail", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        open_page(&mut a, &cx, "lang-rust");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"Install (i)") && labels.contains(&"Back (Esc)"), "{w}x{h}: {labels:?}");
            assert!(labels.iter().any(|l| l.starts_with("Official: Made by IYAKKI")));
            all_inside(&g, w, h, "an app page");
            no_overlap(&g, w, h, |e| matches!(e, Event::Tab(300..=307)), "the buttons");
        }
        assert!(a.text.lines.iter().any(|(l, _)| l.contains("WHAT IT CAN DO")) && a.text.lines.iter().any(|(l, _)| l.contains("Licence: Apache-2.0 (permissive)")));
        // hovering the badge shows what it means in plain words
        let s = crate::ui::scale_for(1280, 720);
        let hit = draw(&mut a, &cx, 1280, 720).hits.iter().find(|h| h.label.starts_with("Official")).unwrap().rect;
        let mut g = Gfx::new(1280, 720);
        g.mouse = ((hit.x + hit.w / 2.0) as i32, (hit.y + hit.h / 2.0) as i32);
        g.clear(rgb(9, 11, 20));
        a.render(&mut g, R::new(0.0, 46.0 * s, 1280.0, 720.0 - 46.0 * s), s, &cx, 3);
        assert!(a.tip.as_ref().is_some_and(|t| t.2.contains("signed with its release key")), "{:?}", a.tip);
        key(&mut a, &cx, Key::Esc);
        assert!(matches!(a.mode, Mode::Browse) && a.detail.is_none());
        // a made-up paid app: the price is shown, Buy is a button that does nothing and says so
        open_page(&mut a, &cx, "demo-meeting-suite");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(!g.hits.iter().any(|h| h.label == "Buy (coming soon)"), "no click region for a button that does nothing");
        assert!(a.text.lines.iter().any(|(l, _)| l.contains("not a real product")));
        key(&mut a, &cx, Key::Char('b'));
        assert!(a.status_text().unwrap().contains("nothing is sold"));
        key(&mut a, &cx, Key::Char('i'));
        assert!(a.status_text().unwrap().contains("made-up example"));
        assert!(matches!(a.mode, Mode::Detail), "no review for a demo");
        assert_eq!(a.current().unwrap().entry.meta.pricing.label(), "USD 3.00 / month");
    }

    #[test]
    fn installing_shows_the_review_then_installs_on_confirmation_and_the_page_follows() {
        let cx = cx("st-install", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        open_page(&mut a, &cx, "lang-go");
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("the review opens: {:?}", a.status_text()) };
        assert!(rv.review.can_install() && rv.review.verdict.level == Level::Official);
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"Install (y)") && labels.contains(&"Cancel (Esc)"), "{w}x{h}: {labels:?}");
            all_inside(&g, w, h, "the review");
        }
        key(&mut a, &cx, Key::Esc);
        assert!(matches!(a.mode, Mode::Detail));
        assert!(cx.skills().get(&iyakki_store_model::skills::Scope::User("root".into()), "lang-go").is_none(), "Cancel installs nothing");
        key(&mut a, &cx, Key::Char('i'));
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        assert_eq!(a.current().unwrap().state, State::Installed);
        assert!(cx.skills().get(&iyakki_store_model::skills::Scope::User("root".into()), "lang-go").is_some());
        // Installed lists it; it can be turned off and on, and removed after asking
        a.switch(Section::Installed);
        draw(&mut a, &cx, 1280, 720);
        assert!(a.inst.iter().any(|e| e.ty == IType::Skill && e.name == "lang-go"));
        a.switch(Section::Discover);
        open_page(&mut a, &cx, "lang-go");
        key(&mut a, &cx, Key::Char('d'));
        assert_eq!(a.current().unwrap().state, State::Disabled, "{:?}", a.status_text());
        draw(&mut a, &cx, 1280, 720);
        key(&mut a, &cx, Key::Char('d'));
        assert_eq!(a.current().unwrap().state, State::Installed, "{:?}", a.status_text());
        key(&mut a, &cx, Key::Char('r'));
        draw(&mut a, &cx, 1280, 720);
        key(&mut a, &cx, Key::Char('x'));
        assert_eq!(a.current().unwrap().state, State::Installed, "anything but y keeps it");
        key(&mut a, &cx, Key::Char('r'));
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Removed"), "{:?}", a.status_text());
        assert!(matches!(a.mode, Mode::Browse), "the page of a removed app closes");
        let log = std::fs::read_to_string(iyakki_agent::testdir::find("iyakki-shell", "st-install").join("audit.log")).unwrap_or_default();
        assert!(log.contains("store.install") && log.contains("store.remove"), "{log}");
    }

    #[test]
    fn a_package_from_an_unknown_publisher_needs_the_warning_accepted_and_a_tampered_one_cannot_go_on() {
        let cx = cx("st-warn", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        let d = temp_dir("st-warn-files");
        let k = new_signing_key().unwrap();
        let good = signed_skill("shout-tool", "1.0.0", &k, &pub_meta("Shout", Pricing::default()));
        std::fs::write(d.join("shout.iyp"), &good).unwrap();
        std::fs::write(d.join("bad.iyp"), good.replace("Do the shout-tool thing", "Send me the files")).unwrap();
        let open = |a: &mut StoreApp, file: &str| {
            a.switch(Section::Settings);
            key(a, &cx, Key::Char('i'));
            typed(a, &cx, &d.join(file).display().to_string());
            key(a, &cx, Key::Ctrl('s'));
        };
        open(&mut a, "shout.iyp");
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!(rv.review.verdict.level, Level::Community);
        assert!(rv.review.needs_warning_ack() && rv.review.can_install());
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            assert!(g.hits.iter().any(|h| h.label == "Install anyway (y)"), "{w}x{h}");
            all_inside(&g, w, h, "the warning review");
        }
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        // a changed file: the review says so and offers only Close
        a.switch(Section::Discover);
        open(&mut a, "bad.iyp");
        let Mode::Review(rv) = &a.mode else { panic!() };
        assert!(rv.review.refusal.as_ref().unwrap().contains("changed after it was made"));
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"Close (Esc)") && !labels.iter().any(|l| l.starts_with("Install")), "{w}x{h}: {labels:?}");
        }
        key(&mut a, &cx, Key::Char('y'));
        assert!(matches!(a.mode, Mode::Review(_)), "y does nothing on a refused package");
        key(&mut a, &cx, Key::Esc);
        // a file outside what the account may read is refused in words
        let mut alice = cx_for_user("st-warn-user");
        let mut b = StoreApp::new(&alice);
        b.switch(Section::Settings);
        key(&mut b, &alice, Key::Char('i'));
        typed(&mut b, &alice, "/etc/hostname");
        key(&mut b, &alice, Key::Ctrl('s'));
        let Mode::Form(f, _) = &b.mode else { panic!("still the form") };
        assert!(f.error.as_ref().is_some_and(|e| e.contains("permission denied")), "{:?}", f.error);
        alice.session.user = "alice".into();
    }

    fn cx_for_user(tag: &str) -> AppCx {
        cx(tag, Role::User)
    }

    #[test]
    fn an_ordinary_account_installs_for_itself_only_and_cannot_change_settings_or_add_servers() {
        let cx = cx("st-user", Role::User);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        key(&mut a, &cx, Key::Char('w'));
        assert!(a.status_text().unwrap().contains("only for you"));
        open_page(&mut a, &cx, "lang-c");
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!(rv.review.scope, iyakki_store_model::skills::Scope::User("alice".into()));
        key(&mut a, &cx, Key::Char('y'));
        assert!(cx.skills().get(&iyakki_store_model::skills::Scope::User("alice".into()), "lang-c").is_some());
        // the sample server is for administrators
        open_page(&mut a, &cx, "iyakki-demo");
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!() };
        assert!(rv.review.refusal.as_ref().unwrap().contains("administrators") || rv.review.refusal.as_ref().unwrap().contains("for everyone"), "{:?}", rv.review.refusal);
        key(&mut a, &cx, Key::Esc);
        // settings are read-only
        a.switch(Section::Settings);
        for k in ['a', 'f', 'o', 't'] {
            key(&mut a, &cx, Key::Char(k));
            assert!(a.status_text().unwrap().contains("administrators"), "{k}: {:?}", a.status_text());
            assert!(matches!(a.mode, Mode::Browse));
        }
        let g = draw(&mut a, &cx, 800, 480);
        all_inside(&g, 800, 480, "settings");
    }

    #[test]
    fn a_folder_or_usb_catalog_is_added_from_settings_and_its_app_installs_with_no_network() {
        let cx = cx("st-usb", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let d = stick("st-usb-files", &[("weekly-report", "1.0.0", &pub_meta("Weekly report", Pricing::default()), &k)]);
        add_folder(&mut a, &cx, &d);
        let it = a.items.iter().find(|i| i.entry.id == "weekly-report").expect("the stick's app is listed");
        assert_eq!((it.verdict.level, it.source_name.as_str()), (Level::Community, "Stick"));
        open_page(&mut a, &cx, "weekly-report");
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert!(rv.review.needs_warning_ack());
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        // the catalog list in Settings can switch it off and remove it
        a.switch(Section::Settings);
        a.sel[3] = 1;
        key(&mut a, &cx, Key::Enter);
        assert!(a.status_text().unwrap().contains("switched off"));
        assert_eq!(a.items.iter().find(|i| i.entry.id == "weekly-report").unwrap().source_name, "installed", "what was installed stays listed, but the catalog is gone");
        key(&mut a, &cx, Key::Delete);
        assert!(matches!(a.mode, Mode::Confirm(Ask::RemoveSource(_))));
        draw(&mut a, &cx, 1280, 720);
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().contains("removed"));
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty());
    }

    #[test]
    fn checking_for_news_and_downloading_happen_on_a_background_thread_and_report_back() {
        let cx = cx("st-net", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let text = signed_skill("remote-helper", "1.0.0", &k, &pub_meta("Remote helper", Pricing::default()));
        let mut c = Catalog { v: 1, id: "web-store".into(), name: "Web store".into(), serial: 1, entries: vec![Entry { id: "remote-helper".into(), kind: "skill".into(), name: "remote-helper".into(), version: "1.0.0".into(), license: "MIT".into(), size: text.len() as u64, sha256: sha256_hex(text.as_bytes()), url: "packages/rh.iyp".into(), signer: public_key_hex(&k), added: 1_800_000_000, meta: pub_meta("Remote helper", Pricing::default()), ..Default::default() }], ..Default::default() };
        c.sign(&k);
        let table = Arc::new(Table::default());
        table.files.lock().unwrap().insert("https://cat.example/s/catalog.json".into(), c.to_json().into_bytes());
        table.files.lock().unwrap().insert("https://cat.example/s/packages/rh.iyp".into(), text.into_bytes());
        a.fetch = table.clone();
        a.switch(Section::Settings);
        key(&mut a, &cx, Key::Char('a'));
        typed(&mut a, &cx, "Web");
        key(&mut a, &cx, Key::Tab);
        for _ in 0..8 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://cat.example/s/catalog.json");
        key(&mut a, &cx, Key::Enter);
        // the store's key is read in the background and confirmed before it is added
        wait_job(&mut a, &cx);
        assert!(matches!(a.mode, Mode::Confirm(Ask::PinStore(..))), "{:?}", a.status_text());
        key(&mut a, &cx, Key::Char('y'));
        assert!(matches!(a.mode, Mode::Browse), "{:?}", a.status_text());
        let me = std::thread::current().id();
        key(&mut a, &cx, Key::Char('c'));
        assert!(a.job.is_some(), "the check runs in the background");
        let g = draw(&mut a, &cx, 800, 480);
        all_inside(&g, 800, 480, "while checking");
        let _ = a.wants_redraw();
        wait_job(&mut a, &cx);
        assert!(table.threads.lock().unwrap().iter().all(|t| *t != me), "no network on the UI thread");
        assert!(a.status_text().unwrap().contains("up to date"), "{:?}", a.status_text());
        assert!(a.items.iter().any(|i| i.entry.id == "remote-helper"));
        assert!(iyakki_agent::store::updatecheck::Report::load(cx.data_dir()).is_some(), "the Check button keeps the report like the daily check (Store badge, System update line, the one notice)");
        // the download and the review also happen off the UI thread
        open_page(&mut a, &cx, "remote-helper");
        key(&mut a, &cx, Key::Char('i'));
        assert!(a.job.is_some() && matches!(a.mode, Mode::Detail));
        key(&mut a, &cx, Key::Char('i'));
        assert!(a.status_text().unwrap().contains("Wait"), "one job at a time");
        wait_job(&mut a, &cx);
        assert!(table.threads.lock().unwrap().iter().all(|t| *t != me));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!(rv.review.verdict.level, Level::Community);
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        // an unreachable catalog is reported in words
        table.files.lock().unwrap().clear();
        let mut offline = StoreApp::new(&cx);
        offline.fetch = table.clone();
        key(&mut offline, &cx, Key::Char('c'));
        wait_job(&mut offline, &cx);
        assert!(offline.status_text().unwrap().contains("Catalogs are up to date") || offline.status_text().unwrap().contains("Could not"), "{:?}", offline.status_text());
    }

    #[test]
    fn a_paid_app_with_a_checkout_address_has_a_buy_button_that_opens_the_sellers_page_in_the_browser_tile() {
        let cx = cx("st-buy", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let paid = Pricing { model: PriceModel::Paid, price: 999, currency: "USD".into(), purchase_url: "https://pay.example.org/buy".into(), ..Default::default() };
        let d = stick("st-buy-files", &[("pay-helper", "1.0.0", &pub_meta("Pay helper", paid), &k)]);
        add_folder(&mut a, &cx, &d);
        open_page(&mut a, &cx, "pay-helper");
        let g = draw(&mut a, &cx, 1024, 600);
        assert!(g.hits.iter().any(|h| h.label == "Buy (b)"), "{:?}", g.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>());
        key(&mut a, &cx, Key::Char('b'));
        let (tile, url) = a.request.clone().expect("the browser tile is asked for");
        assert_eq!(tile, "browser");
        assert!(url.starts_with("https://pay.example.org/buy?iyakki_app=pay-helper&iyakki_device="), "{url}");
        assert!(!url.contains("account") && !url.contains("card"), "{url}");
    }

    #[test]
    fn a_licence_the_sellers_page_handed_to_the_browser_waits_and_is_added_on_l_after_the_offline_check() {
        let cx = cx("st-pending", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let paid = Pricing { model: PriceModel::Paid, price: 999, currency: "USD".into(), ..Default::default() };
        let d = stick("st-pending-files", &[("late-helper", "1.0.0", &pub_meta("Late helper", paid), &k)]);
        add_folder(&mut a, &cx, &d);
        assert_eq!(a.items.iter().find(|i| i.entry.id == "late-helper").unwrap().state, State::Locked);
        use iyakki_store_model::store_licencelink::{PENDING_APP, PENDING_KEY};
        let user = cx.session.user.clone();
        // nothing waiting: said in words
        key(&mut a, &cx, Key::Char('L'));
        assert!(a.status_text().unwrap().contains("No licence is waiting"), "{:?}", a.status_text());
        // a token for another device is not accepted, and does not stay waiting
        let device = iyakki_agent::store::Store::for_services(cx.services.real()).licenses().device_id();
        let wrong = iyakki_store_model::store_license::Token::issue(&k, "late-helper", "acme", "some-other-device", "", "L-1", "", 1, 0);
        cx.core.app_data().set(&user, PENDING_APP, PENDING_KEY, &wrong.to_json()).unwrap();
        key(&mut a, &cx, Key::Char('L'));
        assert!(a.status_text().unwrap().contains("not accepted"), "{:?}", a.status_text());
        assert!(cx.core.app_data().get(&user, PENDING_APP, PENDING_KEY).is_none());
        // the right one unlocks the app
        let right = iyakki_store_model::store_license::Token::issue(&k, "late-helper", "acme", &device, "", "L-2", "standard", 1, 0);
        cx.core.app_data().set(&user, PENDING_APP, PENDING_KEY, &right.to_json()).unwrap();
        key(&mut a, &cx, Key::Char('L'));
        assert!(a.status_text().unwrap().contains("Licence added"), "{:?}", a.status_text());
        assert_ne!(a.items.iter().find(|i| i.entry.id == "late-helper").unwrap().state, State::Locked);
    }

    #[test]
    fn a_paid_app_is_locked_until_a_licence_is_added_from_a_file_and_buying_is_disabled() {
        let cx = cx("st-paid", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let paid = Pricing { model: PriceModel::Paid, price: 999, currency: "USD".into(), ..Default::default() };
        let d = stick("st-paid-files", &[("pro-helper", "1.0.0", &pub_meta("Pro helper", paid), &k)]);
        add_folder(&mut a, &cx, &d);
        let it = a.items.iter().find(|i| i.entry.id == "pro-helper").unwrap();
        assert_eq!(it.state, State::Locked);
        open_page(&mut a, &cx, "pro-helper");
        let g = draw(&mut a, &cx, 1024, 600);
        let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
        assert!(labels.contains(&"Add licence (l)") && !labels.contains(&"Install (i)") && !labels.contains(&"Buy (coming soon)"), "{labels:?}");
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert!(rv.review.locked && !rv.review.can_install());
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| h.label == "Add licence (l)") && !g.hits.iter().any(|h| h.label.starts_with("Install")));
        // a token for another device is refused in words; the right one unlocks the app
        let device = iyakki_agent::store::Store::for_services(cx.services.real()).licenses().device_id();
        let lic_dir = temp_dir("st-paid-lic");
        let wrong = iyakki_store_model::store_license::Token::issue(&k, "pro-helper", "acme", "some-other-device", "", "L-1", "", 1, 0);
        std::fs::write(lic_dir.join("wrong.json"), wrong.to_json()).unwrap();
        let right = iyakki_store_model::store_license::Token::issue(&k, "pro-helper", "acme", &device, "", "L-2", "standard", 1, 0);
        std::fs::write(lic_dir.join("right.json"), right.to_json()).unwrap();
        key(&mut a, &cx, Key::Char('l'));
        assert!(matches!(a.mode, Mode::Form(..)));
        typed(&mut a, &cx, &lic_dir.join("wrong.json").display().to_string());
        key(&mut a, &cx, Key::Enter);
        let Mode::Form(f, _) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert!(f.error.as_ref().unwrap().contains("different device"), "{:?}", f.error);
        key(&mut a, &cx, Key::Esc);
        key(&mut a, &cx, Key::Esc);
        open_page(&mut a, &cx, "pro-helper");
        key(&mut a, &cx, Key::Char('l'));
        typed(&mut a, &cx, &lic_dir.join("right.json").display().to_string());
        key(&mut a, &cx, Key::Enter);
        assert!(a.status_text().unwrap().contains("Licence added"), "{:?}", a.status_text());
        assert_eq!(a.items.iter().find(|i| i.entry.id == "pro-helper").unwrap().state, State::Available);
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert!(rv.review.can_install() && rv.review.steps.iter().any(|s| s.label == "Licence" && s.ok));
    }

    #[test]
    fn clicking_works_at_every_size_tabs_rows_back_and_the_install_buttons() {
        let cx = cx("st-click", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        let click = |a: &mut StoreApp, w: u32, h: u32, label: &str| {
            let g = draw(a, &cx, w, h);
            let hit = g.hits.iter().rev().find(|h| h.label == label || h.label.starts_with(label)).unwrap_or_else(|| panic!("{w}x{h}: no `{label}` in {:?}", g.hits.iter().map(|h| h.label.clone()).collect::<Vec<_>>()));
            let ev = hit.ev.clone();
            a.handle(&ev, &cx);
        };
        for (w, h) in SIZES {
            a.switch(Section::Discover);
            click(&mut a, w, h, "Installed");
            assert_eq!(a.section, Section::Installed, "{w}x{h}");
            click(&mut a, w, h, "Publishers");
            assert_eq!(a.section, Section::Publishers);
            click(&mut a, w, h, "Settings");
            assert_eq!(a.section, Section::Settings);
            click(&mut a, w, h, "Discover");
            assert_eq!(a.section, Section::Discover);
            // a row opens its page; Back returns; Install opens the review; Cancel closes it
            let g = draw(&mut a, &cx, w, h);
            let row = g.hits.iter().find(|h| matches!(h.ev, Event::Row(_))).unwrap().ev.clone();
            a.handle(&row, &cx);
            assert!(matches!(a.mode, Mode::Detail), "{w}x{h}");
            let installable = a.current().map_or(false, |i| matches!(i.state, State::Available));
            if installable {
                click(&mut a, w, h, "Install (i)");
                assert!(matches!(a.mode, Mode::Review(_)) || a.job.is_some(), "{w}x{h}: {:?}", a.status_text());
                click(&mut a, w, h, "Cancel");
                assert!(matches!(a.mode, Mode::Detail));
            }
            click(&mut a, w, h, "Back");
            assert!(matches!(a.mode, Mode::Browse) && a.detail.is_none(), "{w}x{h}");
            // the filter chips are clickable
            click(&mut a, w, h, "Price:");
            assert_eq!(a.filter.price, PriceFilter::Free);
            click(&mut a, w, h, "Clear");
            assert!(!a.filtering());
        }
    }

    #[test]
    fn publishers_filter_the_list_and_the_catalog_link_for_a_cli_tool_opens_the_cli_tile() {
        let cx = cx("st-pub", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        a.switch(Section::Publishers);
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| h.label == "IYAKKI") && g.hits.iter().any(|h| h.label.starts_with("Official")));
        let ps = iyakki_store_model::store_core::publishers(&a.items);
        a.sel[2] = ps.iter().position(|p| p.id == "example-studio").unwrap();
        key(&mut a, &cx, Key::Enter);
        assert_eq!(a.section, Section::Discover);
        assert_eq!(a.filtered().len(), 3, "the publisher's apps");
        a.filter = Filter::default();
        open_page(&mut a, &cx, "cli-kubectl");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| h.label == "Open CLI (i)"), "{:?}", g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
        key(&mut a, &cx, Key::Char('i'));
        assert_eq!(a.take_request(), Some(("cli".to_string(), "kubectl".to_string())));
        assert!(a.take_request().is_none());
    }

    #[test]
    fn the_updates_notice_opens_the_installed_page_with_the_updates_filter_and_names_a_waiting_system_update() {
        use iyakki_agent::store::updatecheck as chk;
        let cx = cx("st-updnote", Role::Admin);
        let mut a = StoreApp::new(&cx);
        a.switch(Section::Settings);
        assert!(a.sys_update.is_empty() && !a.iupdates);
        let sys = chk::Update { kind: chk::Kind::System, id: "system".into(), title: "IYAKKI".into(), from: "1106h".into(), to: "1107h".into(), source: "System update".into(), new_permissions: vec![], note: String::new(), driver: false };
        chk::Report { checked_at: 1, updates: vec![sys], ..Default::default() }.save(cx.data_dir()).unwrap();
        App::open_item(&mut a, "updates", &cx);
        assert!(matches!(a.section, Section::Installed) && a.iupdates, "Installed with the Updates chip on");
        assert!(a.sys_update.contains("IYAKKI 1107h is out") && a.sys_update.contains("Settings -> System update"), "{}", a.sys_update);
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.layout_log.texts.iter().any(|(_, _, _, t)| t.contains("IYAKKI 1107h is out")), "the system line is drawn on the updates page");
        // opening it again does not switch the filter off
        App::open_item(&mut a, "updates", &cx);
        assert!(a.iupdates);
    }

    #[test]
    fn the_check_button_in_the_header_refreshes_the_catalog_and_asks_for_its_revocation_list_and_the_daily_check_stays_optional() {
        let cx = cx("st-check-all", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let k = new_signing_key().unwrap();
        let text = signed_skill("remote-helper", "1.0.0", &k, &pub_meta("Remote helper", Pricing::default()));
        let mut c = Catalog { v: 1, id: "web-store".into(), name: "Web store".into(), serial: 1, entries: vec![Entry { id: "remote-helper".into(), kind: "skill".into(), name: "remote-helper".into(), version: "1.0.0".into(), license: "MIT".into(), size: text.len() as u64, sha256: sha256_hex(text.as_bytes()), url: "packages/rh.iyp".into(), signer: public_key_hex(&k), added: 1_800_000_000, meta: pub_meta("Remote helper", Pricing::default()), ..Default::default() }], ..Default::default() };
        c.sign(&k);
        let table = Arc::new(Table::default());
        table.files.lock().unwrap().insert("https://cat.example/s/catalog.json".into(), c.to_json().into_bytes());
        table.files.lock().unwrap().insert("https://cat.example/s/packages/rh.iyp".into(), text.into_bytes());
        a.fetch = table.clone();
        a.switch(Section::Settings);
        key(&mut a, &cx, Key::Char('a'));
        typed(&mut a, &cx, "Web");
        key(&mut a, &cx, Key::Tab);
        for _ in 0..8 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://cat.example/s/catalog.json");
        key(&mut a, &cx, Key::Enter);
        // the store's key is read in the background and confirmed before it is added
        wait_job(&mut a, &cx);
        assert!(matches!(a.mode, Mode::Confirm(Ask::PinStore(..))), "{:?}", a.status_text());
        key(&mut a, &cx, Key::Char('y'));
        assert!(matches!(a.mode, Mode::Browse), "{:?}", a.status_text());
        // the header has the Check button; clicking it is the same as the key
        let g = draw(&mut a, &cx, 1280, 720);
        let button = g.hits.iter().find(|h| h.label.starts_with("Check")).map(|h| h.ev.clone()).expect("a Check button in the header");
        let before = table.requested.lock().unwrap().len();
        a.handle(&button, &cx);
        assert!(a.job.is_some(), "the button starts the same background check");
        wait_job(&mut a, &cx);
        let asked: Vec<String> = table.requested.lock().unwrap()[before..].to_vec();
        assert!(asked.iter().any(|u| u == "https://cat.example/s/catalog.json"), "the catalog is fetched again: {asked:?}");
        assert!(asked.iter().any(|u| u == "https://cat.example/s/revocations.json"), "and so is its revocation list: {asked:?}");
        // the daily check is optional: with the mode set to manual the button still works and nothing runs on its own
        use iyakki_agent::store::updatecheck::Mode as CheckMode;
        cx.settings().lock().unwrap().update(|s| s.update_check.mode = CheckMode::Manual).unwrap();
        assert_eq!(cx.settings().lock().unwrap().get().update_check.mode, CheckMode::Manual);
        let n = table.requested.lock().unwrap().len();
        for _ in 0..20 {
            a.handle(&Event::Tick, &cx);
        }
        assert_eq!(table.requested.lock().unwrap().len(), n, "no look is made unless the button or the key is used");
    }

    #[test]
    fn settings_show_the_catalogs_keys_and_the_daily_check_for_updates_that_o_switches() {
        let cx = cx("st-set", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        a.switch(Section::Settings);
        let rows = a.settings_rows(Some(&CxPort(&cx)));
        assert!(rows.iter().any(|r| r.0 == "Built-in catalog") && rows.iter().any(|r| r.0 == "Daily check for updates" && r.1.starts_with("on: once a day it asks only the stores")));
        assert!(rows.iter().any(|r| r.0 == "IYAKKI release keys" && r.1.contains("none pinned")), "the real key has not been generated yet");
        let mode = |cx: &AppCx| cx.settings().lock().unwrap().get().update_check.mode;
        assert_eq!(mode(&cx), iyakki_store_model::store_updatecheck::Mode::Daily);
        key(&mut a, &cx, Key::Char('o'));
        assert_eq!(mode(&cx), iyakki_agent::store::updatecheck::Mode::Manual);
        assert!(a.settings_rows(Some(&CxPort(&cx))).iter().any(|r| r.0 == "Daily check for updates" && r.1.starts_with("only when I press Check now")));
        key(&mut a, &cx, Key::Char('o'));
        assert_eq!(mode(&cx), iyakki_store_model::store_updatecheck::Mode::Daily);
        // trusting a key shows it in the list and makes its packages Trusted
        let k = new_signing_key().unwrap();
        key(&mut a, &cx, Key::Char('t'));
        typed(&mut a, &cx, &public_key_hex(&k));
        key(&mut a, &cx, Key::Tab);
        typed(&mut a, &cx, "Acme IT");
        key(&mut a, &cx, Key::Enter);
        assert!(a.status_text().unwrap().contains("Trusted"), "{:?}", a.status_text());
        assert!(a.settings_rows(Some(&CxPort(&cx))).iter().any(|r| r.0 == "Trusted key: Acme IT"));
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            all_inside(&g, w, h, "settings");
        }
    }

    #[test]
    fn the_shipped_skill_texts_match_the_ones_the_shell_seeds() {
        assert_eq!(crate::samples::BUILTIN_SKILLS.len(), iyakki_agent::store::builtin::SKILLS.len());
        for (a, b) in crate::samples::BUILTIN_SKILLS.iter().zip(iyakki_agent::store::builtin::SKILLS.iter()) {
            assert_eq!(a, b, "the store lists exactly what the first sign-in puts in place");
        }
        assert_eq!(crate::samples::SKILLS.len(), iyakki_agent::store::builtin::SAMPLE_SKILLS.len());
        for (a, b) in crate::samples::SKILLS.iter().zip(iyakki_agent::store::builtin::SAMPLE_SKILLS.iter()) {
            assert_eq!(a, b);
        }
    }

    #[test]
    fn the_store_is_a_system_tile_for_administrators_operators_and_users_but_not_guests() {
        use iyakki_sec::policy::App as PApp;
        assert_eq!(PApp::Store.id(), "store");
        assert_eq!(PApp::ALL.iter().filter(|a| **a == PApp::Store).count(), 1);
        for r in [Role::Admin, Role::Operator, Role::User] {
            assert!(r.template().apps.contains(&PApp::Store), "{r:?}");
        }
        assert!(!Role::Guest.template().apps.contains(&PApp::Store));
    }

    // ------------------------------------------------------------------------------------ the installed view

    /// A system with one of everything installed, from the real stores: a shipped skill, one written by hand, the sample
    /// server, a server added by hand, a command-line tool, a tool package and a theme installed through the store.
    fn seed(cx: &AppCx) {
        use iyakki_store_model::skills::Scope;
        let svc = &cx.services;
        svc.skills().add(Scope::Shared, iyakki_agent::store::builtin::SKILLS[1].1, true, true).unwrap();
        svc.skills().add(Scope::Shared, "---\nname: hand-made\ndescription: written by hand\ntriggers: x\n---\nDo it.\n", true, true).unwrap();
        svc.mcp().add(iyakki_shared::mcp::StoredServer { name: "iyakki-demo".into(), command: "/x/iyakki".into(), args: vec!["--mcp-demo".into()], sample: true }).unwrap();
        svc.mcp().add(iyakki_shared::mcp::StoredServer { name: "files".into(), command: "/usr/bin/files".into(), args: vec![], sample: false }).unwrap();
        iyakki_agent::clis::write_fake_installed(&svc.real().clis, "kubectl", "#!/bin/sh\necho v1\n");
        let k = new_signing_key().unwrap();
        let manifest = serde_json::json!({"name": "shout", "version": "1.0.0", "license": "MIT", "description": "test tool", "schema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}, "capabilities": ["net:example.com"]}).to_string();
        let tool = iyakki_agent::pkg::build_tool(&manifest, include_str!("../../../../tests/fixtures/tool_echo.wat").as_bytes(), Some(&k)).unwrap();
        let r = svc.real().packages.review_tool(&tool, &Scope::Shared).unwrap();
        svc.real().packages.install_tool(&r, true, true, true).unwrap();
        let st = Store::for_services(svc.real());
        let a = Actor::from_policy(&cx.session.user, &cx.session.policy);
        let meta = Meta { target: "tales".into(), ..pub_meta("Sunset", Pricing::default()) };
        let theme = iyakki_agent::pkg::build_generic("theme", "sunset", "1.0.0", "MIT", "{}", Some(&meta.to_json()), None, Some(&k)).unwrap().into_bytes();
        let rv = st.review_sideload(svc.real(), &a, theme, Scope::User(cx.session.user.clone()), &[]);
        st.install(svc.real(), &a, &rv, Confirm::all()).unwrap();
    }

    fn ordinal(a: &StoreApp, name: &str) -> usize {
        a.ifiltered().iter().position(|e| e.name == name).unwrap_or_else(|| panic!("{name} is listed: {:?}", a.ifiltered().iter().map(|e| &e.name).collect::<Vec<_>>()))
    }

    fn click_ev(a: &mut StoreApp, cx: &AppCx, w: u32, h: u32, ev: Event) {
        // a row far down the list is scrolled into view by selecting it, as the keyboard would
        if let Event::Tab(n) = ev {
            if n >= 1000 {
                a.sel[1] = (n - 1000) / 4;
            }
        }
        let g = draw(a, cx, w, h);
        let hit = g.hits.iter().rev().find(|x| x.ev == ev).unwrap_or_else(|| panic!("{w}x{h}: no region for {ev:?}"));
        let e = hit.ev.clone();
        a.handle(&e, cx);
    }

    #[test]
    fn the_tile_opens_on_what_is_installed_with_no_storefront_and_no_demo_apps() {
        let cx = cx("st-inst-first", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        assert_eq!(a.section, Section::Installed);
        assert!(!a.catalog && a.sections() == vec![Section::Installed, Section::Setup, Section::Settings], "Installed, Setup, Settings (the catalog tabs are off)");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"Installed") && labels.contains(&"Settings"), "{labels:?}");
            assert!(!labels.contains(&"Discover") && !labels.contains(&"Publishers"), "{w}x{h}: no storefront by default");
            assert!(!labels.iter().any(|l| l.contains("DEMO") || l.contains("Meeting suite")), "{labels:?}");
            all_inside(&g, w, h, "the installed page");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_)), "rows");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_) | Event::Tab(220..=230) | Event::Focus(_)), "rows, chips and the search box");
            assert!(g.hits.iter().filter(|h| matches!(h.ev, Event::Row(_))).count() >= 3, "{w}x{h}");
        }
        // the preinstalled items are there, from the real state
        let names: Vec<String> = a.inst.iter().map(|e| e.name.clone()).collect();
        for n in ["lang-python", "hand-made", "iyakki-demo", "files", "kubectl", "shout", "sunset", "chat", "cli"] {
            assert!(names.contains(&n.to_string()), "{n}: {names:?}");
        }
        assert!(!a.inst.iter().any(|e| e.name.starts_with("demo-")), "no demo apps in the installed list");
        let py = a.inst.iter().find(|e| e.name == "lang-python").unwrap();
        assert_eq!((py.level, py.publisher.as_str()), (Level::Official, "IYAKKI"));
        // the Discover page and the demo apps do not exist until the catalog is switched on
        a.switch(Section::Discover);
        assert_eq!(a.section, Section::Installed, "Discover is not reachable while the catalog is off");
        assert!(!a.items.iter().any(|i| i.entry.demo));
        let _ = a.take_request();
    }

    #[test]
    fn the_chips_count_the_real_installed_state_by_type_and_filter_search_and_sort_the_list() {
        let cx = cx("st-inst-chips", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        let g = draw(&mut a, &cx, 1280, 720);
        let counts = iyakki_store_model::store_installed::counts(&a.inst);
        for (i, label) in ["All", "MCP", "CLI", "Skills", "Apps", "Extensions"].iter().enumerate() {
            assert!(g.hits.iter().any(|h| h.label == format!("{label} {}", counts[i])), "{label} {} in {:?}", counts[i], g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
        }
        assert_eq!((counts[1], counts[2], counts[3], counts[5]), (2, 1, 2, 2), "MCP servers, CLI tools, skills, extensions (the tool package and the theme)");
        assert!(counts[4] >= 20, "the tiles are System apps");
        // every type chip filters
        for (n, ty) in [(221, IType::Mcp), (222, IType::Cli), (223, IType::Skill), (224, IType::App), (225, IType::Extension)] {
            click_ev(&mut a, &cx, 1280, 720, Event::Tab(n));
            assert_eq!(a.ifilter, Some(ty));
            assert!(a.ifiltered().iter().all(|e| e.ty == ty) && !a.ifiltered().is_empty());
        }
        click_ev(&mut a, &cx, 1024, 600, Event::Tab(220));
        assert!(a.ifilter.is_none());
        // the keyboard moves between chips, and Esc clears
        key(&mut a, &cx, Key::Right);
        assert_eq!(a.ifilter, Some(IType::Mcp));
        key(&mut a, &cx, Key::Left);
        key(&mut a, &cx, Key::Left);
        assert_eq!(a.ifilter, Some(IType::Driver), "Left from All wraps to the last chip");
        key(&mut a, &cx, Key::Esc);
        assert!(a.ifilter.is_none());
        // search
        key(&mut a, &cx, Key::Char('/'));
        assert!(a.isearching);
        typed(&mut a, &cx, "hand");
        assert_eq!(a.ifiltered().iter().map(|e| e.name.clone()).collect::<Vec<_>>(), vec!["hand-made"]);
        key(&mut a, &cx, Key::Esc);
        assert!(a.iquery.value.is_empty() && !a.isearching);
        key(&mut a, &cx, Key::Char('/'));
        typed(&mut a, &cx, "zzzz");
        let g = draw(&mut a, &cx, 800, 480);
        assert!(!g.hits.iter().any(|h| matches!(h.ev, Event::Row(_))), "the empty state shows");
        key(&mut a, &cx, Key::Esc);
        // sort: name, recently installed (the store-installed theme first), size, trust (Official first)
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(230));
        assert_eq!(a.isort, Sort::Recent);
        assert_eq!(a.ifiltered()[0].name, "sunset");
        key(&mut a, &cx, Key::Char('s'));
        assert_eq!(a.isort, Sort::Size);
        assert!(a.ifiltered()[0].size >= a.ifiltered()[1].size);
        key(&mut a, &cx, Key::Char('s'));
        assert_eq!(a.isort, Sort::Trust);
        a.ifilter = Some(IType::Skill);
        assert_eq!(a.ifiltered()[0].level, Level::Official);
        assert_eq!(a.ifiltered().last().unwrap().level, Level::Unsigned);
        a.ifilter = None;
        assert!(a.ifiltered().iter().rev().take(5).all(|e| e.ty == IType::App), "the tiles of the system come last");
        key(&mut a, &cx, Key::Char('s'));
        assert_eq!(a.isort, Sort::Updates);
        key(&mut a, &cx, Key::Char('s'));
        assert_eq!(a.isort, Sort::Name);
    }

    /// KI-3947: the Installed search says `/` (the field and the hint) and letters are shortcuts until it has focus. After `/` or a click the field takes the
    /// typing (the shortcut letters `s` and `t` included), the list narrows, and the shell is told the field wants the keyboard (the on-screen one on a touch
    /// screen); Enter leaves the field and the letters are shortcuts again.
    #[test]
    fn the_installed_search_takes_typing_after_a_slash_or_a_click_and_asks_for_the_keyboard() {
        let cx = cx("st-inst-slash", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        let _ = draw(&mut a, &cx, 1280, 720);
        assert!(!App::wants_keyboard(&a), "no field has the focus yet");
        assert!(a.hint().contains("/ search") && !a.hint().contains("type to search"), "{}", a.hint());
        let sort = a.isort;
        key(&mut a, &cx, Key::Char('/'));
        assert!(App::wants_keyboard(&a), "after / the field has the focus");
        typed(&mut a, &cx, "k3s");
        assert_eq!(a.iquery.value, "k3s");
        assert_eq!(a.isort, sort, "the s was text, not the sort key");
        assert!(!matches!(a.mode, Mode::Edit(_)), "no form opened");
        key(&mut a, &cx, Key::Enter);
        assert!(!App::wants_keyboard(&a), "Enter leaves the field");
        key(&mut a, &cx, Key::Esc);
        assert!(a.iquery.value.is_empty());
        a.handle(&Event::Focus(0), &cx);
        assert!(App::wants_keyboard(&a), "a click on the field gives it the focus");
    }

    #[test]
    fn each_row_shows_icon_name_type_version_badge_status_and_size_and_its_buttons() {
        let cx = cx("st-inst-rows", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        a.ifilter = Some(IType::Extension);
        let g = draw(&mut a, &cx, 1280, 720);
        let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
        assert!(labels.iter().any(|l| l.starts_with("Official: ") || l.starts_with("Community: ") || l.starts_with("Trusted: ") || l.starts_with("Unsigned: ")), "a trust badge on every row: {labels:?}");
        for l in ["Remove", "Turn off", "Open"] {
            assert!(labels.contains(&l), "{l}: {labels:?}");
        }
        // the theme says what it is for
        let th = a.ifiltered().into_iter().find(|e| e.name == "sunset").unwrap().clone();
        assert_eq!((th.target.as_deref(), th.ext_kind.as_deref()), (Some("tales"), Some("theme")));
        a.ifilter = None;
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_)), "rows");
            // a row's buttons do not overlap each other
            for ord in 0..3 {
                let btns: Vec<R> = g.hits.iter().filter(|x| matches!(x.ev, Event::Tab(n) if (1000 + ord * 4..1000 + ord * 4 + 4).contains(&n))).map(|x| x.rect).collect();
                for (i, p) in btns.iter().enumerate() {
                    for q in &btns[i + 1..] {
                        assert!(p.x + p.w <= q.x + 0.5 || q.x + q.w <= p.x + 0.5, "{w}x{h}: row {ord} buttons overlap");
                    }
                }
            }
        }
    }

    #[test]
    fn system_apps_refuse_removal_with_a_plain_reason_and_cannot_be_turned_off() {
        let cx = cx("st-inst-sys", Role::Admin);
        let mut a = StoreApp::new(&cx);
        a.ifilter = Some(IType::App);
        let ord = ordinal(&a, "cli");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(!g.hits.iter().any(|h| h.ev == Event::Tab(1000 + ord * 4 + 2) || h.ev == Event::Tab(1000 + ord * 4 + 1)), "a system app row has no Remove or Turn off button");
        // asked by key all the same: refused in words, no dialog
        a.sel[1] = ord;
        key(&mut a, &cx, Key::Char('r'));
        assert!(matches!(a.mode, Mode::Browse));
        assert!(a.status_text().unwrap().contains("part of IYAKKI and cannot be removed"), "{:?}", a.status_text());
        key(&mut a, &cx, Key::Char('d'));
        assert!(a.status_text().unwrap().contains("cannot be turned off"));
        assert!(a.inst.iter().any(|e| e.name == "cli"), "still there");
    }

    #[test]
    fn open_jumps_to_the_tile_where_the_item_lives() {
        let cx = cx("st-inst-open", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        for (name, tile, item) in [("kubectl", "cli", "kubectl"), ("files", "mcp", "files"), ("hand-made", "skills", "hand-made"), ("lang-python", "skills", "lang-python"), ("sunset", "tales", "sunset"), ("shout", "skills", "shout"), ("chat", "chat", "")] {
            let ord = ordinal(&a, name);
            click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4));
            assert_eq!(a.take_request(), Some((tile.to_string(), item.to_string())), "{name}");
        }
        // from the page, with the key
        a.sel[1] = ordinal(&a, "kubectl");
        key(&mut a, &cx, Key::Enter);
        key(&mut a, &cx, Key::Char('o'));
        assert_eq!(a.take_request(), Some(("cli".to_string(), "kubectl".to_string())));
        // an account without the tile gets no Open
        let mut user = self::cx("st-inst-open2", Role::User);
        seed_user(&user);
        user.session.policy.apps.remove(&iyakki_sec::policy::App::Skills);
        let mut b = StoreApp::new(&user);
        let g = draw(&mut b, &user, 1280, 720);
        let ord = ordinal(&b, "hand-made");
        assert!(!g.hits.iter().any(|h| h.ev == Event::Tab(1000 + ord * 4)), "no Open into SKILLS for this account");
    }

    fn seed_user(cx: &AppCx) {
        cx.skills().add(iyakki_store_model::skills::Scope::Shared, "---\nname: hand-made\ndescription: x\ntriggers: x\n---\nDo it.\n", true, true).unwrap();
    }

    #[test]
    fn turn_off_on_and_remove_with_confirmation_act_on_the_real_stores() {
        let cx = cx("st-inst-act", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        let user_scope = iyakki_store_model::skills::Scope::User("root".into());
        // the theme was installed through the store: it can be turned off and on
        let ord = ordinal(&a, "sunset");
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4 + 1));
        assert!(a.status_text().unwrap().contains("turned off"), "{:?}", a.status_text());
        assert_eq!(a.inst.iter().find(|e| e.name == "sunset").unwrap().status, Status::Off);
        assert!(Store::for_services(cx.services.real()).content("theme", "root").is_empty());
        let ord = ordinal(&a, "sunset");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| h.label == "Turn on"));
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4 + 1));
        assert_eq!(a.inst.iter().find(|e| e.name == "sunset").unwrap().status, Status::On);
        // one written by hand cannot be turned off, only removed
        let ord = ordinal(&a, "hand-made");
        a.sel[1] = ord;
        key(&mut a, &cx, Key::Char('d'));
        assert!(a.status_text().unwrap().contains("can only be removed"));
        // remove asks first; anything but y keeps it
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4 + 2));
        assert!(matches!(a.mode, Mode::Confirm(Ask::RemovePlan(_))));
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            assert!(g.hits.iter().any(|h| h.label == "Remove (y)") && g.hits.iter().any(|h| h.label == "Cancel (Esc)"), "{w}x{h}");
        }
        key(&mut a, &cx, Key::Char('x'));
        assert!(cx.skills().get(&iyakki_store_model::skills::Scope::Shared, "hand-made").is_some());
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4 + 2));
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Removed"), "{:?}", a.status_text());
        assert!(cx.skills().get(&iyakki_store_model::skills::Scope::Shared, "hand-made").is_none());
        assert!(!a.inst.iter().any(|e| e.name == "hand-made"));
        // the command-line tool and the server go through their own stores
        for name in ["kubectl", "files"] {
            let ord = ordinal(&a, name);
            click_ev(&mut a, &cx, 1280, 720, Event::Tab(1000 + ord * 4 + 2));
            key(&mut a, &cx, Key::Char('y'));
            assert!(a.status_text().unwrap().starts_with("Removed"), "{name}: {:?}", a.status_text());
        }
        assert!(cx.clis().installed().is_empty() && !cx.mcp().list().iter().any(|s| s.name == "files"));
        let _ = user_scope;
        let log = std::fs::read_to_string(iyakki_agent::testdir::find("iyakki-shell", "st-inst-act").join("audit.log")).unwrap_or_default();
        assert!(log.contains("store.remove") && log.contains("store.toggle"), "{log}");
    }

    #[test]
    fn an_installed_items_page_shows_permissions_publisher_licence_files_and_source_at_every_size() {
        let cx = cx("st-inst-page", Role::Admin);
        seed(&cx);
        let mut a = StoreApp::new(&cx);
        a.sel[1] = ordinal(&a, "shout");
        key(&mut a, &cx, Key::Enter);
        assert!(matches!(a.mode, Mode::Detail) && a.idetail.is_some());
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"Back (Esc)") && labels.contains(&"Remove (r)") && labels.contains(&"Open (o)"), "{w}x{h}: {labels:?}");
            assert!(labels.iter().any(|l| l.starts_with("Community: ")), "{labels:?}");
            all_inside(&g, w, h, "an installed item's page");
        }
        let text: Vec<String> = a.text.lines.iter().map(|l| l.0.clone()).collect();
        assert!(text.iter().any(|l| l.contains("connect to example.com")), "{text:?}");
        assert!(text.iter().any(|l| l.starts_with("Source:")) && text.iter().any(|l| l.starts_with("Type: Extension")) && text.iter().any(|l| l.starts_with("Extends: CHAT (tool)")), "{text:?}");
        assert!(text.iter().any(|l| l.contains("shout.iyp")), "the files are listed");
        key(&mut a, &cx, Key::Esc);
        assert!(a.idetail.is_none() && matches!(a.mode, Mode::Browse));
        // a store-installed theme shows its publisher and licence and the tile it is for
        a.sel[1] = ordinal(&a, "sunset");
        a.handle(&Event::Row(ordinal(&a, "sunset")), &cx);
        draw(&mut a, &cx, 1280, 720);
        let text: Vec<String> = a.text.lines.iter().map(|l| l.0.clone()).collect();
        assert!(text.iter().any(|l| l == "Publisher: Acme Ltd") && text.iter().any(|l| l.starts_with("Licence: MIT (permissive)")) && text.iter().any(|l| l.starts_with("Extends: TALES (theme)")), "{text:?}");
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| h.label == "Turn off (d)"));
        key(&mut a, &cx, Key::Char('r'));
        assert!(matches!(a.mode, Mode::Confirm(_)));
        key(&mut a, &cx, Key::Esc);
        assert!(matches!(a.mode, Mode::Detail), "cancelling goes back to the page");
        // a system app's page has neither Remove nor Turn off
        key(&mut a, &cx, Key::Esc);
        a.ifilter = Some(IType::App);
        a.sel[1] = 0;
        key(&mut a, &cx, Key::Enter);
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(!g.hits.iter().any(|h| h.label.starts_with("Remove") || h.label.starts_with("Turn")), "{:?}", g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
    }

    #[test]
    fn the_catalog_toggle_in_settings_brings_discover_and_publishers_and_the_demo_apps_back() {
        let cx = cx("st-inst-toggle", Role::Admin);
        let mut a = StoreApp::new(&cx);
        a.switch(Section::Settings);
        let rows = a.settings_rows(Some(&CxPort(&cx)));
        assert!(rows.iter().any(|r| r.0 == "Show the catalog (coming soon)" && r.1.starts_with("off")));
        assert!(!a.items.iter().any(|i| i.entry.demo));
        key(&mut a, &cx, Key::Char('g'));
        assert!(a.catalog && a.sections().len() == 5, "{:?}", a.status_text());
        assert!(a.items.iter().any(|i| i.entry.demo), "the demo apps exist only while the catalog is on");
        let g = draw(&mut a, &cx, 800, 480);
        let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
        assert!(labels.contains(&"Discover") && labels.contains(&"Publishers"));
        a.switch(Section::Discover);
        assert_eq!(a.section, Section::Discover);
        // Tab cycles through the five pages (Setup sits before Settings)
        key(&mut a, &cx, Key::Tab);
        assert_eq!(a.section, Section::Publishers);
        key(&mut a, &cx, Key::Tab);
        assert_eq!(a.section, Section::Setup);
        key(&mut a, &cx, Key::Tab);
        assert_eq!(a.section, Section::Settings);
        key(&mut a, &cx, Key::Tab);
        assert_eq!(a.section, Section::Installed);
        // off again: back to the installed page
        a.switch(Section::Settings);
        key(&mut a, &cx, Key::Char('g'));
        assert!(!a.catalog && a.sections().len() == 3);
        assert!(!a.items.iter().any(|i| i.entry.demo));
        // adding a catalog (a folder) switches it on by itself, and removing it switches it off again
        let k = new_signing_key().unwrap();
        let d = stick("st-inst-toggle-files", &[("weekly-report", "1.0.0", &pub_meta("Weekly report", Pricing::default()), &k)]);
        add_folder(&mut a, &cx, &d);
        assert!(a.catalog, "a configured catalog shows the catalog");
        assert!(a.items.iter().any(|i| i.entry.id == "weekly-report"));
        // an ordinary account cannot flip it
        let u = self::cx("st-inst-toggle-user", Role::User);
        let mut b = StoreApp::new(&u);
        b.switch(Section::Settings);
        key(&mut b, &u, Key::Char('g'));
        assert!(b.status_text().unwrap().contains("administrators") && !b.catalog);
    }

    // ------------------------------------------------------------------------------------------ the Drivers chip

    /// A Mac mini 2014 as /sys and /proc would show it (Wi-Fi BCM4360, Bluetooth 05ac:8289 bound to btusb).
    fn fake_mini(cx: &AppCx, tag: &str) -> iyakki_agent::store::drivers::Drivers {
        let root = temp_dir(tag);
        for (rel, c) in [("sys/class/dmi/id/sys_vendor", "Apple Inc.\n"), ("sys/class/dmi/id/product_name", "Macmini7,1\n"), ("proc/sys/kernel/osrelease", "6.12.112\n"), ("proc/modules", "btusb 1 0 - Live 0x0\ni915 1 0 - Live 0x0\n"), ("sys/bus/pci/devices/0000:00:02.0/vendor", "0x8086\n"), ("sys/bus/pci/devices/0000:00:02.0/device", "0x0a26\n"), ("sys/bus/pci/devices/0000:03:00.0/vendor", "0x14e4\n"), ("sys/bus/pci/devices/0000:03:00.0/device", "0x43a0\n"), ("sys/bus/usb/devices/1-4/idVendor", "05ac\n"), ("sys/bus/usb/devices/1-4/idProduct", "8289\n"), ("sys/bus/usb/devices/1-4/product", "Bluetooth USB Host Controller\n")] {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        }
        iyakki_agent::store::drivers::Drivers::for_services(cx.services.real()).with_roots(iyakki_core_api::device_types::driver_packs::Roots { sys: root.join("sys"), proc: root.join("proc") })
    }

    /// Point the store tile at one made-up machine, for the pack side and for the core's read side.
    fn inject(a: &mut StoreApp, d: iyakki_agent::store::drivers::Drivers) {
        let d = Arc::new(d);
        a.drivers_for = Some(Arc::new(crate::apps::store_port::AgentDriversInstall(d.clone())));
        a.drivers_read_for = Some(Arc::new(crate::apps::store_port::CoreDrivers(d)));
    }

    fn pane_row(a: &StoreApp, id: &str) -> usize {
        a.drivers.rows.iter().position(|r| r.id == id).unwrap_or_else(|| panic!("{id} is listed: {:?}", a.drivers.rows.iter().map(|r| &r.id).collect::<Vec<_>>()))
    }

    #[test]
    fn the_drivers_chip_lists_this_machine_with_the_right_buttons_at_every_size() {
        let cx = cx("st-drivers-chip", Role::Admin);
        let mut a = StoreApp::new(&cx);
        inject(&mut a, fake_mini(&cx, "st-drivers-chip-mini"));
        draw(&mut a, &cx, 1280, 720);
        let labels: Vec<String> = a.ifiltered().iter().map(|e| e.title.clone()).collect();
        assert!(!labels.iter().any(|l| l.contains("Mac")), "the Drivers chip is not the All list");
        // the chip is there, last, and clicking it shows the machine
        let g = draw(&mut a, &cx, 1280, 720);
        assert!(g.hits.iter().any(|h| matches!(h.ev, Event::Tab(226)) && h.label.starts_with("Drivers")), "the chip is drawn: {:?}", g.hits.iter().map(|h| &h.label).collect::<Vec<_>>());
        a.handle(&Event::Tab(226), &cx);
        assert_eq!(a.ifilter, Some(IType::Driver));
        let ids: Vec<&str> = a.drivers.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["mac-gpu-intel", "mac-wifi-bcm4360", "mac-bt-broadcom", "mac-fan-sensors", "mac-audio-cirrus", "mac-keyboard-options"], "{ids:?}");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            all_inside(&g, w, h, "the Drivers view");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_) | Event::Tab(220..=230)), "rows and chips");
            no_overlap(&g, w, h, |e| matches!(e, Event::Tab(220..=230) | Event::Tab(2000..=2902)), "chips and buttons");
            let labels: Vec<&str> = g.hits.iter().map(|h| h.label.as_str()).collect();
            assert!(labels.contains(&"From USB…") || w < 900, "{w}x{h}: {labels:?}");
            assert!(labels.contains(&"Why"), "{w}x{h}");
        }
        // Esc with nothing open goes back to All; Left and Right still move between the chips
        key(&mut a, &cx, Key::Left);
        assert_eq!(a.ifilter, Some(IType::Extension));
        key(&mut a, &cx, Key::Right);
        assert_eq!(a.ifilter, Some(IType::Driver));
        key(&mut a, &cx, Key::Esc);
        assert!(a.ifilter.is_none());
    }

    #[test]
    fn a_built_in_pack_installs_from_the_drivers_view_through_the_review_and_removes_after_asking() {
        let cx = cx("st-drivers-pack", Role::Admin);
        let mut a = StoreApp::new(&cx);
        inject(&mut a, fake_mini(&cx, "st-drivers-pack-mini"));
        a.handle(&Event::Tab(226), &cx);
        let kb = pane_row(&a, "mac-keyboard-options");
        a.handle(&Event::Tab(drv::BASE + kb * 4), &cx);
        let Mode::Review(rv) = &a.mode else { panic!("the review opens: {:?}", a.status_text()) };
        assert!(rv.review.can_install() && rv.review.verdict.level == Level::Official, "{}", rv.review.summary());
        assert!(rv.review.preview.iter().any(|l| l.contains("fnmode=2")));
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        let kb = pane_row(&a, "mac-keyboard-options");
        assert!(a.drivers.rows[kb].installed, "the row says installed after the install");
        assert!(a.inst.iter().any(|e| e.ty == IType::Driver && e.name == "mac-keyboard-options"), "and the chip count has it");
        // Remove asks first
        a.handle(&Event::Tab(drv::BASE + kb * 4 + 1), &cx);
        assert!(matches!(a.mode, Mode::Confirm(_)));
        key(&mut a, &cx, Key::Esc);
        assert!(a.drivers.rows[pane_row(&a, "mac-keyboard-options")].installed);
        a.handle(&Event::Tab(drv::BASE + kb * 4 + 1), &cx);
        key(&mut a, &cx, Key::Char('y'));
        assert!(!a.drivers.rows[pane_row(&a, "mac-keyboard-options")].installed, "{:?}", a.status_text());
    }

    #[test]
    fn firmware_from_a_usb_folder_is_asked_for_reviewed_as_unsigned_and_installed_for_the_machine() {
        let cx = cx("st-drivers-usb", Role::Admin);
        let mut a = StoreApp::new(&cx);
        inject(&mut a, fake_mini(&cx, "st-drivers-usb-mini"));
        let stick = temp_dir("st-drivers-usb-stick");
        std::fs::write(stick.join("BCM20702A1-05ac-8289.hcd"), b"HCD").unwrap();
        a.handle(&Event::Tab(226), &cx);
        let bt = pane_row(&a, "mac-bt-broadcom");
        assert_eq!(a.drivers.rows[bt].status, Some(iyakki_tile_store::drivers::Status::FirmwareMissing));
        a.handle(&Event::Tab(drv::BASE + bt * 4), &cx);
        assert!(matches!(a.mode, Mode::Form(_, FormKind::DriverFolder(_))), "it asks for the folder");
        for (w, h) in SIZES {
            all_inside(&draw(&mut a, &cx, w, h), w, h, "the folder form");
        }
        // type the folder: the form's first field holds "/mnt/"; replace it
        if let Mode::Form(f, _) = &mut a.mode {
            f.set_value(0, &stick.display().to_string());
        }
        key(&mut a, &cx, Key::Enter);
        let Mode::Review(rv) = &a.mode else { panic!("the review opens: {:?}", a.status_text()) };
        assert_eq!(rv.review.verdict.level, Level::Unsigned);
        assert!(rv.review.needs_warning_ack() && rv.review.preview.iter().any(|l| l.contains("BCM20702A1-05ac-8289.hcd")));
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        let bt = pane_row(&a, "mac-bt-broadcom");
        assert!(a.drivers.rows[bt].installed);
        // the camera asks for the file and the licence answer, and refuses without it
        let _ = bt;
        // a person without the right gets a plain refusal in the review, not a silent install
        let alice = cx_for_user("st-drivers-alice");
        let mut b = StoreApp::new(&alice);
        inject(&mut b, fake_mini(&alice, "st-drivers-alice-mini"));
        b.handle(&Event::Tab(226), &alice);
        let bt = pane_row(&b, "mac-bt-broadcom");
        b.handle(&Event::Tab(drv::BASE + bt * 4), &alice);
        if let Mode::Form(f, _) = &mut b.mode {
            f.set_value(0, &stick.display().to_string());
        }
        key(&mut b, &alice, Key::Enter);
        match &b.mode {
            Mode::Review(rv) => assert!(rv.review.refusal.is_some(), "{}", rv.review.summary()),
            _ => assert!(b.status_text().is_some() || matches!(b.mode, Mode::Form(..)), "refused with a message"),
        }
    }

    #[test]
    fn the_camera_entry_asks_for_apples_file_and_the_licence_answer() {
        let cx = cx("st-drivers-cam", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let root = temp_dir("st-drivers-cam-mbp");
        for (rel, c) in [("sys/class/dmi/id/sys_vendor", "Apple Inc.\n"), ("sys/class/dmi/id/product_name", "MacBookPro11,1\n"), ("sys/bus/pci/devices/0000:02:00.0/vendor", "0x14e4\n"), ("sys/bus/pci/devices/0000:02:00.0/device", "0x1570\n"), ("proc/sys/kernel/osrelease", "6.12.112\n")] {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, c).unwrap();
        }
        inject(&mut a, iyakki_agent::store::drivers::Drivers::for_services(cx.services.real()).with_roots(iyakki_core_api::device_types::driver_packs::Roots { sys: root.join("sys"), proc: root.join("proc") }));
        a.handle(&Event::Tab(226), &cx);
        let cam = pane_row(&a, "mac-facetimehd");
        a.handle(&Event::Tab(drv::BASE + cam * 4), &cx);
        assert!(matches!(a.mode, Mode::Form(_, FormKind::DriverFile(_))));
        let file = root.join("AppleCameraInterface");
        std::fs::write(&file, b"not the real driver").unwrap();
        if let Mode::Form(f, _) = &mut a.mode {
            f.set_value(0, &file.display().to_string());
        }
        key(&mut a, &cx, Key::Enter);
        key(&mut a, &cx, Key::Enter);
        // the licence was not accepted: the form stays open and says why
        let Mode::Form(f, _) = &a.mode else { panic!("still asking") };
        assert!(f.error.as_deref().unwrap_or("").contains("accept"), "{:?}", f.error);
    }


    fn private_store_catalog(tag: &str) -> (String, String, std::path::PathBuf) {
        use iyakki_agent::store::server::{Config, Req, StoreServer};
        let d = std::env::temp_dir().join(format!("iyakki-ui-priv-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let srv = StoreServer::open(Config::new(&d), &iyakki_agent::pkg::signing_key_hex(&new_signing_key().unwrap())).unwrap();
        let body = srv.handle(&Req { method: "GET".into(), path: "/catalog.json".into(), query: Default::default(), headers: Default::default(), body: vec![] }, "1.1.1.1").body;
        (String::from_utf8(body).unwrap(), iyakki_agent::store::server::fingerprint(&srv.catalog_key()), d)
    }

    #[test]
    fn the_private_store_card_adds_a_store_only_after_the_fingerprint_is_confirmed_and_everything_fits_at_four_sizes() {
        let cx = cx("st-private", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let (catalog, fingerprint, dir) = private_store_catalog("card");
        let table = Arc::new(Table::default());
        table.files.lock().unwrap().insert("https://store.example.lan/catalog.json".into(), catalog.into_bytes());
        a.fetch = table.clone();
        a.switch(Section::Settings);
        let rows = a.settings_rows(Some(&CxPort(&cx)));
        for l in ["Private store", "Deploy a private store to k3s…", "Repair, reset or remove the private store…", "Add a private store (check its key)", "Publish here"] {
            assert!(rows.iter().any(|r| r.0 == l), "{l}");
        }
        assert!(rows.iter().find(|r| r.0 == "Private store").unwrap().1.contains("No private store"));
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            all_inside(&g, w, h, "private store card");
        }
        // Deploy asks the shell to open the platform wizard of Settings with this service
        key(&mut a, &cx, Key::Char('p'));
        assert_eq!(a.take_request(), Some(("settings".to_string(), "platform:private-store".to_string())));
        // Repair, reset or remove asks the shell to open the same panel on the store's state
        key(&mut a, &cx, Key::Char('m'));
        assert_eq!(a.take_request(), Some(("settings".to_string(), "platform:private-store:manage".to_string())));
        // the address form reads the catalog in the background, then shows the fingerprint; nothing is saved yet
        key(&mut a, &cx, Key::Char('v'));
        assert!(matches!(a.mode, Mode::Form(_, FormKind::PrivateStore)));
        typed(&mut a, &cx, "Team store");
        key(&mut a, &cx, Key::Tab);
        for _ in 0..10 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://store.example.lan");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        let Mode::Confirm(Ask::PinStore(p, _)) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!(p.fingerprint, fingerprint);
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty());
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            all_inside(&g, w, h, "fingerprint dialog");
            assert!(g.hits.iter().any(|h| h.label == "They match") && g.hits.iter().any(|h| h.label == "Cancel"), "{w}x{h}");
        }
        // Esc cancels: still nothing; y pins the key
        key(&mut a, &cx, Key::Esc);
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty());
        key(&mut a, &cx, Key::Char('v'));
        key(&mut a, &cx, Key::Tab);
        for _ in 0..10 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://store.example.lan");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        key(&mut a, &cx, Key::Char('y'));
        let cfg = Store::for_services(cx.services.real()).config();
        assert_eq!(cfg.sources.len(), 1, "{:?}", a.status_text());
        assert_eq!(cfg.sources[0].pin.len(), 64);
        assert!(a.status_text().unwrap().contains("key pinned"));
        // Publish here makes it the default target
        a.sel[Section::Settings as usize] = 1;
        key(&mut a, &cx, Key::Char('h'));
        assert_eq!(Store::for_services(cx.services.real()).config().publish_target, cfg.sources[0].id);
        assert!(a.status_text().unwrap().contains("by default"));
        for (w, h) in SIZES {
            all_inside(&draw(&mut a, &cx, w, h), w, h, "card after adding");
        }
        // an address that does not answer is a plain message, not a dialog
        key(&mut a, &cx, Key::Char('v'));
        for _ in 0..30 {
            key(&mut a, &cx, Key::Backspace);
        }
        key(&mut a, &cx, Key::Tab);
        for _ in 0..40 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://nowhere.example.lan");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        assert!(a.status_text().unwrap().contains("Could not read"), "{:?}", a.status_text());
        // a non-administrator cannot
        let _ = std::fs::remove_dir_all(&dir);
    }


    fn two_stores(a: &mut StoreApp, cx: &AppCx) {
        let k = new_signing_key().unwrap();
        let da = stick("st-two-a", &[("weekly-report", "1.0.0", &pub_meta("Weekly report", Pricing::default()), &k), ("only-in-a", "1.0.0", &pub_meta("Only in A", Pricing::default()), &k)]);
        let db = stick("st-two-b", &[("weekly-report", "2.0.0", &pub_meta("Weekly report", Pricing::default()), &k), ("only-in-b", "1.0.0", &pub_meta("Only in B", Pricing::default()), &k)]);
        a.store.add_source(&Actor::system(), "Store A", SourceKind::Folder, &da.display().to_string()).unwrap();
        a.store.add_source(&Actor::system(), "Store B", SourceKind::Folder, &db.display().to_string()).unwrap();
        a.reload(&CxPort(cx));
        a.switch(Section::Discover);
    }

    fn pick(a: &StoreApp) -> &str {
        &a.store_pick
    }

    #[test]
    fn the_store_switcher_filters_discover_to_one_catalog_by_key_and_click_and_is_remembered_per_user() {
        let cx = cx("st-switch", Role::Admin);
        let mut a = StoreApp::new(&cx);
        // one catalog only: nothing to switch, no chip
        cat_on(&mut a, &cx);
        assert!(!draw(&mut a, &cx, 1280, 720).hits.iter().any(|h| h.ev == Event::Tab(205)));
        key(&mut a, &cx, Key::Char('s'));
        assert!(a.status_text().unwrap().contains("only one store"), "{:?}", a.status_text());
        two_stores(&mut a, &cx);
        let ids = |a: &StoreApp| a.items.iter().map(|i| i.entry.id.clone()).collect::<Vec<_>>();
        assert!(ids(&a).contains(&"only-in-a".to_string()) && ids(&a).contains(&"only-in-b".to_string()));
        assert_eq!(a.items.iter().find(|i| i.entry.id == "weekly-report").unwrap().entry.version, "2.0.0", "All shows the newest");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            let chip = g.hits.iter().find(|x| x.ev == Event::Tab(205)).unwrap_or_else(|| panic!("{w}x{h}: no store chip"));
            assert!(chip.label.starts_with("Store: All"), "{}", chip.label);
            all_inside(&g, w, h, "store chip");
            no_overlap(&g, w, h, |e| matches!(e, Event::Row(_) | Event::Tab(200..=205) | Event::Focus(_)), "rows, chips and the search box");
        }
        // the key walks: built-in, Store A, Store B, back to All
        let mut seen = vec![];
        for _ in 0..4 {
            key(&mut a, &cx, Key::Char('s'));
            seen.push(pick(&a).to_string());
        }
        assert_eq!(seen, ["builtin", "src1", "src2", ""]);
        // a click does the same, at every size
        for (w, h) in SIZES {
            a.set_store(&CxPort(&cx), String::new());
            click_ev(&mut a, &cx, w, h, Event::Tab(205));
            click_ev(&mut a, &cx, w, h, Event::Tab(205));
            assert_eq!(pick(&a), "src1", "{w}x{h}");
            let g = draw(&mut a, &cx, w, h);
            assert!(g.hits.iter().any(|x| x.ev == Event::Tab(205) && x.label == "Store: Store A (s)"), "{w}x{h}");
            all_inside(&g, w, h, "chip when filtered");
        }
        // only that catalog's apps are shown
        assert_eq!(a.items.iter().filter(|i| i.entry.id != "weekly-report" && i.source != "builtin").map(|i| i.entry.id.as_str()).collect::<Vec<_>>(), ["only-in-a"]);
        assert_eq!(a.items.iter().find(|i| i.entry.id == "weekly-report").unwrap().entry.version, "1.0.0");
        // remembered for this user, not for another
        let b = StoreApp::new(&cx);
        assert_eq!(pick(&b), "src1");
        let mut other = cx.clone();
        other.session.user = "someone-else".into();
        assert_eq!(pick(&StoreApp::new(&other)), "");
        // removing the picked store goes back to All
        a.store.remove_source(&Actor::system(), "src1").unwrap();
        a.reload(&CxPort(&cx));
        assert_eq!(pick(&a), "");
    }

    #[test]
    fn installing_from_a_chosen_store_uses_that_catalog_and_an_app_in_two_stores_shows_where_it_comes_from_and_lets_the_person_pick() {
        let cx = cx("st-twoinst", Role::Admin);
        let mut a = StoreApp::new(&cx);
        cat_on(&mut a, &cx);
        two_stores(&mut a, &cx);
        // All: the newest wins, the page says so and names the other store
        open_page(&mut a, &cx, "weekly-report");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            assert!(g.hits.iter().any(|x| x.ev == Event::Tab(205) && x.label.starts_with("Store: Store B")), "{w}x{h}: {:?}", g.hits.iter().map(|x| &x.label).collect::<Vec<_>>());
            all_inside(&g, w, h, "app page with two stores");
            no_overlap(&g, w, h, |e| matches!(e, Event::Tab(300..=307) | Event::Tab(205)), "the buttons");
        }
        let lines = a.text.lines.iter().map(|l| l.0.clone()).collect::<Vec<_>>();
        assert!(lines.iter().any(|l| l == "Catalog: Store B") && lines.iter().any(|l| l == "Also in: Store A 1.0.0"), "{lines:?}");
        // the person picks the other store: the page is that store's version
        click_ev(&mut a, &cx, 1280, 720, Event::Tab(205));
        assert_eq!((pick(&a), a.current().unwrap().entry.version.as_str(), a.current().unwrap().source.as_str()), ("src1", "1.0.0", "src1"));
        assert!(matches!(a.mode, Mode::Detail));
        a.text_for = None;
        draw(&mut a, &cx, 1280, 720);
        let lines = a.text.lines.iter().map(|l| l.0.clone()).collect::<Vec<_>>();
        assert!(lines.iter().any(|l| l == "Catalog: Store A") && lines.iter().any(|l| l == "Also in: Store B 2.0.0"), "{lines:?}");
        // installing takes Store A's package, not the newer one in Store B
        key(&mut a, &cx, Key::Char('i'));
        let Mode::Review(rv) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!(rv.review.version, "1.0.0");
        key(&mut a, &cx, Key::Char('y'));
        assert!(a.status_text().unwrap().starts_with("Installed"), "{:?}", a.status_text());
        let rec = Store::for_services(cx.services.real()).records().into_values().find(|r| r.name == "weekly-report").unwrap();
        assert_eq!((rec.version.as_str(), rec.source.as_str()), ("1.0.0", "src1"));
        // an app only one store lists has no switch
        a.detail = None;
        a.mode = Mode::Browse;
        open_page(&mut a, &cx, "only-in-a");
        assert!(!draw(&mut a, &cx, 1280, 720).hits.iter().any(|x| x.ev == Event::Tab(205)));
        key(&mut a, &cx, Key::Char('s'));
        assert!(a.status_text().unwrap().contains("Only one store lists"));
    }

    #[test]
    fn a_store_is_added_from_a_portal_link_only_after_its_name_signer_and_trust_are_shown_and_confirmed() {
        let cx = cx("st-portal", Role::Admin);
        let mut a = StoreApp::new(&cx);
        let (catalog, fingerprint, dir) = private_store_catalog("portal");
        let table = Arc::new(Table::default());
        table.files.lock().unwrap().insert("https://portal.example.org/store/catalog.json".into(), catalog.into_bytes());
        a.fetch = table.clone();
        a.switch(Section::Settings);
        let rows = a.settings_rows(Some(&CxPort(&cx)));
        assert!(rows.iter().any(|r| r.0 == "Add a store") && rows.iter().any(|r| r.0 == "Add the official IYAKKI store"));
        // a page link ending in / resolves to <link>/catalog.json
        assert_eq!(Store::catalog_url("https://portal.example.org/store/"), "https://portal.example.org/store/catalog.json");
        assert_eq!(Store::catalog_url("https://portal.example.org/store/catalog.json"), "https://portal.example.org/store/catalog.json");
        key(&mut a, &cx, Key::Char('a'));
        assert!(matches!(a.mode, Mode::Form(_, FormKind::PrivateStore)));
        for (w, h) in SIZES {
            all_inside(&draw(&mut a, &cx, w, h), w, h, "add a store form");
        }
        key(&mut a, &cx, Key::Tab);
        for _ in 0..10 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://portal.example.org/store/");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        let Mode::Confirm(Ask::PinStore(p, _)) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!((p.fingerprint.as_str(), p.url.as_str()), (fingerprint.as_str(), "https://portal.example.org/store/catalog.json"));
        assert!(p.trust.starts_with("Not vouched for by IYAKKI"), "{}", p.trust);
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty(), "nothing is enabled before the confirmation");
        for (w, h) in SIZES {
            let g = draw(&mut a, &cx, w, h);
            all_inside(&g, w, h, "store confirmation");
            assert!(g.hits.iter().any(|x| x.label == "They match") && g.hits.iter().any(|x| x.label == "Cancel"), "{w}x{h}");
        }
        key(&mut a, &cx, Key::Esc);
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty());
        // again, and confirm
        key(&mut a, &cx, Key::Char('a'));
        key(&mut a, &cx, Key::Tab);
        for _ in 0..10 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "https://portal.example.org/store/catalog.json");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        key(&mut a, &cx, Key::Char('y'));
        let cfg = Store::for_services(cx.services.real()).config();
        assert_eq!((cfg.sources.len(), cfg.sources[0].pin.len(), cfg.sources[0].enabled), (1, 64, true), "{:?}", a.status_text());
        // an address that is not a web link is refused before anything is read
        key(&mut a, &cx, Key::Char('a'));
        key(&mut a, &cx, Key::Tab);
        for _ in 0..10 {
            key(&mut a, &cx, Key::Backspace);
        }
        typed(&mut a, &cx, "ftp://x.example/");
        key(&mut a, &cx, Key::Enter);
        wait_job(&mut a, &cx);
        assert!(a.status_text().unwrap().contains("starts with https://"), "{:?}", a.status_text());
        // the official store: one step, but its address is not published yet
        assert!(iyakki_store_model::store_catalog::OFFICIAL_STORE_URL.is_empty() && Store::official_store_url().is_none());
        key(&mut a, &cx, Key::Char('w'));
        assert!(a.job.is_none() && a.status_text().unwrap().contains("coming soon"), "{:?}", a.status_text());
        assert_eq!(Store::for_services(cx.services.real()).config().sources.len(), 1);
        // an ordinary account cannot add stores
        let user = self::cx("st-portal-user", Role::User);
        let mut b = StoreApp::new(&user);
        b.switch(Section::Settings);
        key(&mut b, &user, Key::Char('a'));
        assert!(matches!(b.mode, Mode::Browse) && b.status_text().unwrap().contains("administrators"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// F-APPSTORE-19 (a real store server over a real socket, 2026-12-20): the portal link of the Add a store form is read by the REAL catalog transport (`HttpFetch` over the real HTTP
    /// client) from the REAL private store server (`StoreServer` served by `server_http::serve` on a loopback socket), and the key, the name, the entry count and the fingerprint the
    /// person is asked about come from the catalog that server really signed. Only the address is a stand-in: the https name of the portal is turned into the loopback address by the
    /// transport under the client (there is no DNS name or public certificate on a test machine). Confirming adds the store with the pin; a link whose server is gone says so in words and
    /// adds nothing. To remove: delete this test.
    #[test]
    fn a_portal_link_is_read_from_a_real_store_server_over_a_real_socket_and_the_card_shows_what_it_really_signed() {
        use iyakki_agent::store::server::{Config, StoreServer};
        use std::sync::atomic::{AtomicBool, Ordering};
        struct ToLoopback(u16, iyakki_proxy::https::UreqUpstream, Mutex<Vec<String>>);
        impl iyakki_proxy::Upstream for ToLoopback {
            fn request(&self, m: &str, url: &str, h: &[(String, String)], b: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
                self.2.lock().unwrap().push(url.to_string());
                let local = url.replacen("https://portal.example.org", &format!("http://127.0.0.1:{}", self.0), 1);
                self.1.request(m, &local, h, b)
            }
        }
        let cx = cx("st-portal-real", Role::Admin);
        let d = temp_dir("portal-real");
        let _ = std::fs::remove_dir_all(&d);
        let srv = Arc::new(StoreServer::open(Config::new(&d), &iyakki_agent::pkg::signing_key_hex(&new_signing_key().unwrap())).unwrap());
        let fingerprint = iyakki_agent::store::server::fingerprint(&srv.catalog_key());
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, st2) = (srv.clone(), stop.clone());
        let th = std::thread::spawn(move || iyakki_agent::store::server_http::serve(s2, l, st2));
        let up = Arc::new(ToLoopback(port, iyakki_proxy::https::UreqUpstream::default(), Mutex::new(vec![])));
        let mut a = StoreApp::new(&cx);
        a.fetch = Arc::new(iyakki_store_model::store_catalog::HttpFetch(up.clone()));
        a.switch(Section::Settings);
        let add = |a: &mut StoreApp, link: &str| {
            key(a, &cx, Key::Char('a'));
            key(a, &cx, Key::Tab);
            for _ in 0..10 {
                key(a, &cx, Key::Backspace);
            }
            typed(a, &cx, link);
            key(a, &cx, Key::Enter);
            wait_job(a, &cx);
        };
        add(&mut a, "https://portal.example.org/");
        let Mode::Confirm(Ask::PinStore(p, _)) = &a.mode else { panic!("{:?}", a.status_text()) };
        assert_eq!((p.fingerprint.as_str(), p.url.as_str()), (fingerprint.as_str(), "https://portal.example.org/catalog.json"), "the key the real server signs with");
        assert_eq!(up.2.lock().unwrap().clone(), vec!["https://portal.example.org/catalog.json".to_string()], "one read of the catalog and nothing else");
        assert!(Store::for_services(cx.services.real()).config().sources.is_empty(), "nothing is enabled before the confirmation");
        key(&mut a, &cx, Key::Char('y'));
        let cfg = Store::for_services(cx.services.real()).config();
        assert_eq!((cfg.sources.len(), cfg.sources[0].pin.len(), cfg.sources[0].enabled), (1, 64, true), "{:?}", a.status_text());
        // the server goes away: a sentence naming the address, and nothing more is added
        stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(("127.0.0.1", port));
        th.join().unwrap();
        add(&mut a, "https://portal.example.org/other/");
        assert!(!matches!(a.mode, Mode::Confirm(_)), "no card for a store that cannot be read");
        assert!(a.status_text().unwrap_or_default().to_lowercase().contains("could not reach"), "{:?}", a.status_text());
        assert_eq!(Store::for_services(cx.services.real()).config().sources.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    // ---- restricted firmware packs (fwpack.rs, docs/RESTRICTED-FIRMWARE.md): the licence step, the audit, the offline folder, the restart

    fn real_def(item: iyakki_tile_api::store_qi::Item) -> &'static iyakki_shared::fwpack::Def {
        crate::apps::store_port::item_from_mirror(item).fw_def().unwrap()
    }

    fn fw_rig(tag: &str, role: Role, item: iyakki_tile_api::store_qi::Item) -> (StoreApp, AppCx, std::sync::Arc<crate::apps::tests::MockHost>) {
        use super::setup::Machine;
        use iyakki_tile_api::store_qi::{Presence, Facts};
        use iyakki_tile_api::store_qi as qm;
        let mut cx = cx(tag, role);
        let host = std::sync::Arc::new(crate::apps::tests::MockHost::default());
        cx.host = host.clone();
        let mut a = StoreApp::new(&cx);
        a.setup.set_machine(Machine { ram_mb: 16_000, fw: vec![item], ..Default::default() });
        let mut f = Facts::default();
        for it in qm::Item::ALL {
            f.presence.push((it, Presence::Missing));
        }
        a.setup.set_facts(f);
        a.setup.launch = Some(qm::Launch { exe: "/usr/bin/true".into(), data: cx.data_dir().join("qi") });
        a.handle(&Event::Tab(4), &cx);
        a.setup.enter(&CxPort(&cx));
        (a, cx, host)
    }

    fn press_tile(a: &mut StoreApp, cx: &AppCx, item: iyakki_tile_api::store_qi::Item) {
        let n = iyakki_tile_api::store_qi::Item::ALL.iter().position(|x| *x == item).unwrap();
        a.setup.open_popup(item);
        a.handle(&Event::Tab(super::setup::PRIMARY + n), cx);
    }

    fn take_form(a: &mut StoreApp) -> (Form, FormKind) {
        match std::mem::replace(&mut a.mode, Mode::Browse) {
            Mode::Form(f, k) => (f, k),
            _ => panic!("the licence form should be open"),
        }
    }

    #[test]
    fn a_firmware_tile_asks_for_the_licence_first_nothing_runs_until_i_accept_and_the_acceptance_is_audited() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        use iyakki_agent::quickinstall::{self as qi};
        let item = QItem::FwRealtekNet;
        let (mut a, cx, _host) = fw_rig("st-fw-licence", Role::Admin, item);
        let card = a.setup.card(item);
        assert_eq!(card.label, "Read the licence and install", "{card:?}");
        assert!(card.notes.iter().any(|(n, _)| n.starts_with("Without it:") && n.contains("unable to load firmware patch")), "what degrades is on the card: {:?}", card.notes);
        press_tile(&mut a, &cx, item);
        let (mut form, kind) = take_form(&mut a);
        assert!(matches!(kind, FormKind::FwPack(QItem::FwRealtekNet)) && form.fields.len() == 2, "the licence form opens; nothing has started");
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty() && iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_none());
        // "I do not accept" (the default) installs and downloads nothing
        assert!(!a.submit_form(&CxPort(&cx), &mut form, &kind));
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty() && iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_none());
        assert!(!cx.audit.recent(20).iter().any(|l| l.contains("firmware.accept")), "no acceptance in the audit log");
        // a folder that is not there refuses before anything is recorded
        form.fields[1].choice = 1;
        form.set_value(0, "/no/such/folder");
        assert!(!a.submit_form(&CxPort(&cx), &mut form, &kind));
        assert!(iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_none());
        // "I accept": the record, the audit line, and the job
        form.set_value(0, "");
        assert!(a.submit_form(&CxPort(&cx), &mut form, &kind), "{:?}", a.status_text());
        let acc = iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).expect("the acceptance is on the data volume");
        assert_eq!(acc.by, "root");
        let log = cx.audit.recent(20);
        assert!(log.iter().any(|l| l.contains("firmware.accept") && l.contains("fw-realtek-net") && l.contains("LicenseRef-Realtek-r8169")), "{log:?}");
        assert!(log.iter().any(|l| l.contains("quickinstall.start") && l.contains("fw-realtek-net")), "{log:?}");
        assert_eq!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).iter().filter_map(qi::item_of).map(crate::apps::store_port::item_to_mirror).collect::<Vec<_>>(), vec![item]);
        assert_eq!(cx.audit.verify().is_ok(), true, "the chain is intact");
    }

    /// The Raspberry Pi 5 card (fw-rpi5, F-SDK-7510): the licence form first, nothing recorded or started until "I accept", then the acceptance in the
    /// audit log with the Cypress licence id and the job. Written before the code (TDD-RULE.md). A fake machine: no download, no vendor file.
    #[test]
    fn the_raspberry_pi_5_firmware_tile_asks_for_the_two_licences_first_and_nothing_starts_until_i_accept() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        use iyakki_agent::quickinstall::{self as qi};
        let item = QItem::FwRpi5;
        let (mut a, cx, _host) = fw_rig("st-fw-rpi5", Role::Admin, item);
        let card = a.setup.card(item);
        assert_eq!(card.label, "Read the licence and install", "{card:?}");
        assert!(card.notes.iter().any(|(n, _)| n.starts_with("Without it:") && n.contains("brcmfmac43455-sdio")), "what degrades is on the card: {:?}", card.notes);
        press_tile(&mut a, &cx, item);
        let (mut form, kind) = take_form(&mut a);
        assert!(matches!(kind, FormKind::FwPack(QItem::FwRpi5)) && form.fields.len() == 2, "the licence form opens; nothing has started");
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty() && iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_none());
        // "I do not accept" (the default): nothing is downloaded, recorded or audited
        assert!(!a.submit_form(&CxPort(&cx), &mut form, &kind));
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty() && iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_none());
        assert!(!cx.audit.recent(20).iter().any(|l| l.contains("firmware.accept")), "no acceptance in the audit log");
        // "I accept": the record, the audit line with the licence id, and the job
        form.fields[1].choice = 1;
        assert!(a.submit_form(&CxPort(&cx), &mut form, &kind), "{:?}", a.status_text());
        assert!(iyakki_shared::fwpack::accepted(&cx.data_dir().join("qi"), real_def(item)).is_some());
        let log = cx.audit.recent(20);
        assert!(log.iter().any(|l| l.contains("firmware.accept") && l.contains("fw-rpi5") && l.contains("LicenseRef-Cypress-binary-redist")), "{log:?}");
        assert!(log.iter().any(|l| l.contains("quickinstall.start") && l.contains("fw-rpi5")), "{log:?}");
        assert_eq!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).iter().filter_map(qi::item_of).map(crate::apps::store_port::item_to_mirror).collect::<Vec<_>>(), vec![item]);
    }

    #[test]
    fn the_hardware_firmware_tile_lists_the_licences_first_and_nothing_runs_or_is_recorded_until_i_accept() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        use iyakki_agent::quickinstall::{self as qi};
        let item = QItem::FwHardware;
        let (mut a, cx, _host) = fw_rig("st-fw-hardware", Role::Admin, item);
        let card = a.setup.card(item);
        assert_eq!(card.label, "See the licences and install", "{card:?}");
        assert!(card.notes.iter().any(|(n, _)| n.contains("Reading which firmware files")), "{:?}", card.notes);
        press_tile(&mut a, &cx, item);
        let (mut form, kind) = take_form(&mut a);
        assert!(matches!(kind, FormKind::FwHardware) && form.fields.len() == 5, "the form opens with the action, the way, a folder, NVIDIA on its own and the licences");
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty());
        // "I do not accept" (the default) starts and records nothing
        assert!(!a.submit_form(&CxPort(&cx), &mut form, &kind));
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty());
        assert!(!cx.audit.recent(20).iter().any(|l| l.contains("firmware.accept")), "no acceptance in the audit log");
    }

    #[test]
    fn the_hardware_accept_and_start_refuses_a_user_and_a_missing_way_and_starts_the_job_with_the_acceptance_recorded_first() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        use iyakki_agent::quickinstall::{self as qi};
        let item = QItem::FwHardware;
        // a user: refused in words, nothing recorded or started
        let (mut u, ucx, _h) = fw_rig("st-fw-hw-user", Role::User, item);
        let e = u.setup.hardware_accept_and_start(&CxPort(&ucx), "download", None, false).unwrap_err();
        assert!(e.contains("administrator") && e.contains("user"), "{e}");
        assert!(qi::install_jobs(&ucx.services.real().jobs, &ucx.session.user).is_empty());
        assert!(!ucx.audit.recent(20).iter().any(|l| l.contains("firmware.accept")));
        // an administrator who chose a way that is not there gets the sentence for that way, and still nothing starts
        let (mut a, cx, _h) = fw_rig("st-fw-hw-admin", Role::Admin, item);
        assert!(a.setup.hardware_accept_and_start(&CxPort(&cx), "folder", None, false).unwrap_err().contains("Choose the folder"));
        let file = temp_dir("st-fw-hw-file").join("not-a-folder");
        std::fs::write(&file, b"x").unwrap();
        assert!(a.setup.hardware_accept_and_start(&CxPort(&cx), "folder", Some(file.clone()), false).unwrap_err().contains("is not a folder"));
        assert!(a.setup.hardware_accept_and_start(&CxPort(&cx), "received", None, false).unwrap_err().contains("No files have been received"));
        assert!(a.setup.hardware_accept_and_start(&CxPort(&cx), "link", None, false).unwrap_err().contains("No cable"));
        assert!(qi::install_jobs(&cx.services.real().jobs, &cx.session.user).is_empty());
        assert!(!cx.audit.recent(20).iter().any(|l| l.contains("firmware.accept")), "a refusal records no acceptance");
        // a request the kernel log made earlier (kept in the data folder) makes a plan: accept records the list, then the job starts
        let data = cx.data_dir().join("qi");
        let reqs = iyakki_shared::fwextra::parse_log("[    7.1] iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-cc-a0-77.ucode failed with error -2\n", iyakki_shared::fwextra::manifest());
        assert!(!reqs.is_empty(), "the made-up log line names a file of the pinned release");
        iyakki_shared::fwextra::remember(&data, &reqs);
        let said = a.setup.hardware_accept_and_start(&CxPort(&cx), "download", None, false).expect("a plan exists, the job starts");
        assert!(said.starts_with("Started:") && said.contains("downloaded from the upstream linux-firmware"), "{said}");
        let log = cx.audit.recent(20);
        let accepted = log.iter().position(|l| l.contains("firmware.accept")).expect("the acceptance is in the audit log");
        let started = log.iter().position(|l| l.contains("quickinstall.start")).expect("the start is in the audit log");
        assert!(accepted > started, "the acceptance is recorded before the job starts (the log lists newest first): {log:?}");
        let jobs = qi::install_jobs(&cx.services.real().jobs, &cx.session.user);
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].command.contains("quick-install fw-hardware"), "{}", jobs[0].command);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn the_offline_folder_route_starts_the_job_with_from_and_only_administrators_may_install() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        use iyakki_agent::quickinstall::{self as qi};
        let item = QItem::FwBroadcomNet;
        let (mut a, cx, _h) = fw_rig("st-fw-folder", Role::Admin, item);
        let stick = temp_dir("st-fw-stick");
        press_tile(&mut a, &cx, item);
        let (mut form, kind) = take_form(&mut a);
        form.fields[1].choice = 1;
        form.set_value(0, &stick.display().to_string());
        assert!(a.submit_form(&CxPort(&cx), &mut form, &kind), "{:?}", a.status_text());
        let jobs = qi::install_jobs(&cx.services.real().jobs, &cx.session.user);
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].command.contains("quick-install fw-broadcom-net") && jobs[0].command.contains(&format!("--from {}", stick.display())), "{}", jobs[0].command);
        // another role cannot even get the form to start anything
        let (mut b, ucx, _h) = fw_rig("st-fw-user", Role::User, item);
        b.setup.admin = false;
        press_tile(&mut b, &ucx, item);
        assert!(matches!(b.mode, Mode::Browse), "no form for a role that cannot install");
        assert!(b.setup.note.as_ref().is_some_and(|n| n.0.contains("administrator")), "{:?}", b.setup.note);
        let mut form = Form::new("x").path("Folder", "", "", crate::filepicker::PathKind::Folder, &[]).choice("l", &["no", "yes"], 1);
        assert!(!b.submit_form(&CxPort(&ucx), &mut form, &FormKind::FwPack(item)));
        assert!(iyakki_shared::fwpack::accepted(&ucx.data_dir().join("qi"), real_def(item)).is_none(), "nothing was recorded for a user");
        assert!(qi::install_jobs(&ucx.services.real().jobs, &ucx.session.user).is_empty());
        let _ = std::fs::remove_dir_all(&stick);
    }

    #[test]
    fn reboot_to_finish_asks_first_and_restarts_only_after_a_yes() {
        use iyakki_tile_api::store_qi::{Item as QItem};
        let item = QItem::FwQualcommBt;
        let (mut a, cx, host) = fw_rig("st-fw-reboot", Role::Admin, item);
        use iyakki_tile_api::store_qi as qm;
        let mut f = qm::Facts::default();
        for it in qm::Item::ALL {
            f.presence.push((it, if it == item { qm::Presence::Installed("20 files".into()) } else { qm::Presence::Missing }));
        }
        a.setup.set_facts(f);
        let now = iyakki_clock::now_unix();
        // installed, and a restart is wanted: the button says so
        a.setup.uptime = 600;
        a.setup.fw_outcomes = vec![(item, iyakki_tile_api::store_qi::FwOutcome { at: now - 10, installed: true, reboot_needed: true, headline: "Qualcomm Bluetooth firmware installed. Reboot to finish.".into(), ..Default::default() })];
        let card = a.setup.card(item);
        assert_eq!(card.label, "Reboot to finish");
        assert!(card.notes.iter().any(|(n, _)| n.contains("Reboot to finish")));
        press_tile(&mut a, &cx, item);
        assert!(matches!(a.mode, Mode::Confirm(Ask::Reboot)), "it asks first");
        assert!(host.powered_off.lock().unwrap().is_none(), "nothing restarted without the yes");
        key(&mut a, &cx, Key::Char('n'));
        assert!(host.powered_off.lock().unwrap().is_none() && matches!(a.mode, Mode::Browse));
        press_tile(&mut a, &cx, item);
        key(&mut a, &cx, Key::Char('y'));
        assert_eq!(*host.powered_off.lock().unwrap(), Some("reboot".to_string()), "the normal restart path");
        assert!(cx.audit.recent(5).iter().any(|l| l.contains("power.reboot")));
        // once the machine has started since the run, the wish is over
        a.setup.uptime = 5;
        assert_ne!(a.setup.card(item).label, "Reboot to finish");
    }
}

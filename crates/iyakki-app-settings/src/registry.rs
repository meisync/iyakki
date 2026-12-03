//! The registry of the Settings host (plan section 2.3 and 5): the panels of the 16 area crates, in one list. FROZEN after wave 0: the sixteen
//! `extend(...)` lines in [`Registry::new`] are written once and an area lane never edits this file (it fills its own crate's `panels()`).

use iyakki_settings_panel::{Open, SettingsPanel};

/// What an area crate declares about itself (its `AREA`, `GROUP`, `PAGES`) next to its panels.
pub struct AreaEntry {
    pub area: &'static str,
    pub group: &'static str,
    pub pages: &'static [&'static str],
    /// How many panels the area has put in (0 in wave 0).
    pub panels: usize,
    /// The title of each page as the old screen named it (`(page, title)`, from the area's `TITLES`); a page not listed is shown by its capitalised id.
    pub titles: &'static [(&'static str, &'static str)],
    /// The words each page is found by in the search (`(page, words)`, from the area's `KEYWORDS`); the host reads them for pages that have no panel.
    pub keywords: &'static [(&'static str, &'static str)],
}

/// Where an `open` request lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A panel of the registry answers: its index in [`Registry::panels`].
    Panel(usize),
    /// A page an area declares but has not put a panel in yet: the old screen still shows it (the area's name).
    Declared(&'static str),
    /// Nothing answers.
    Unknown,
}

#[derive(Default)]
pub struct Registry {
    areas: Vec<AreaEntry>,
    panels: Vec<Box<dyn SettingsPanel>>,
}

impl Registry {
    /// Add one area: its declaration and its panels (a panel whose `area()` is another crate's is a bug, refused by `panels_agree_with_areas`).
    pub fn extend(&mut self, area: &'static str, group: &'static str, pages: &'static [&'static str], panels: Vec<Box<dyn SettingsPanel>>) {
        self.areas.push(AreaEntry { area, group, pages, panels: panels.len(), titles: &[], keywords: &[] });
        self.panels.extend(panels);
    }

    /// Give an area's pages their titles (KI-1055: the list shows "Last session log", not `Sessionlog`, for a page that has no panel yet).
    pub fn titled(&mut self, area: &str, titles: &'static [(&'static str, &'static str)]) {
        if let Some(a) = self.areas.iter_mut().find(|a| a.area == area) {
            a.titles = titles;
        }
    }

    /// Give an area's pages their search words (KI-1058: `wifi` finds the Network page before it has a panel).
    pub fn keyworded(&mut self, area: &str, keywords: &'static [(&'static str, &'static str)]) {
        if let Some(a) = self.areas.iter_mut().find(|a| a.area == area) {
            a.keywords = keywords;
        }
    }

    /// The words a page is found by, or an empty string.
    pub fn page_keywords(&self, page: &str) -> &'static str {
        self.areas.iter().flat_map(|a| a.keywords.iter()).find(|(p, _)| *p == page).map(|(_, w)| *w).unwrap_or("")
    }

    /// The title of a page: the one its area declares, else its id capitalised.
    pub fn page_title(&self, page: &str) -> String {
        self.areas.iter().flat_map(|a| a.titles.iter()).find(|(p, _)| *p == page).map(|(_, t)| (*t).to_string()).unwrap_or_else(|| crate::pretty(page))
    }

    /// The registry of the sixteen areas, in the order of the plan (2.4). One line per area; frozen.
    pub fn new() -> Registry {
        use iyakki_app_settings_account as account;
        use iyakki_app_settings_agents as agents;
        use iyakki_app_settings_browser as browser;
        use iyakki_app_settings_cluster as cluster;
        use iyakki_app_settings_data as data;
        use iyakki_app_settings_developer as developer;
        use iyakki_app_settings_firewall_shares as firewall_shares;
        use iyakki_app_settings_look as look;
        use iyakki_app_settings_models as models;
        use iyakki_app_settings_netservices as netservices;
        use iyakki_app_settings_network as network;
        use iyakki_app_settings_people as people;
        use iyakki_app_settings_screen as screen;
        use iyakki_app_settings_sound_keys as sound_keys;
        use iyakki_app_settings_system as system;
        use iyakki_app_settings_voice as voice;
        let mut r = Registry::default();
        r.extend(account::AREA, account::GROUP, account::PAGES, account::panels());
        r.extend(data::AREA, data::GROUP, data::PAGES, data::panels());
        r.extend(people::AREA, people::GROUP, people::PAGES, people::panels());
        r.extend(system::AREA, system::GROUP, system::PAGES, system::panels());
        r.extend(models::AREA, models::GROUP, models::PAGES, models::panels());
        r.extend(voice::AREA, voice::GROUP, voice::PAGES, voice::panels());
        r.extend(agents::AREA, agents::GROUP, agents::PAGES, agents::panels());
        r.extend(browser::AREA, browser::GROUP, browser::PAGES, browser::panels());
        r.extend(network::AREA, network::GROUP, network::PAGES, network::panels());
        r.extend(netservices::AREA, netservices::GROUP, netservices::PAGES, netservices::panels());
        r.extend(firewall_shares::AREA, firewall_shares::GROUP, firewall_shares::PAGES, firewall_shares::panels());
        r.extend(screen::AREA, screen::GROUP, screen::PAGES, screen::panels());
        r.extend(look::AREA, look::GROUP, look::PAGES, look::panels());
        r.extend(sound_keys::AREA, sound_keys::GROUP, sound_keys::PAGES, sound_keys::panels());
        r.extend(developer::AREA, developer::GROUP, developer::PAGES, developer::panels());
        r.extend(cluster::AREA, cluster::GROUP, cluster::PAGES, cluster::panels());
        // the page titles of the areas that declare them (KI-1055); each area lane adds its own line here
        r.titled(system::AREA, system::TITLES);
        r.titled(people::AREA, people::TITLES);
        r.titled(agents::AREA, agents::TITLES);
        r.titled(browser::AREA, browser::TITLES);
        r.titled(network::AREA, network::TITLES);
        r.keyworded(network::AREA, network::KEYWORDS);
        r.titled(models::AREA, models::TITLES);
        r.titled(voice::AREA, voice::TITLES);
        r
    }

    /// The same registry with the panels of `area` replaced by `panels` (the shell gives the area's panels over its real ports; the frozen
    /// `Registry::new` builds them over in-memory fakes). The area's declaration stays; its panel count follows. An unknown area changes nothing.
    pub fn with_panels(mut self, area: &str, panels: Vec<Box<dyn SettingsPanel>>) -> Registry {
        let Some(at) = self.areas.iter().position(|a| a.area == area) else { return self };
        let start: usize = self.areas[..at].iter().map(|a| a.panels).sum();
        let old = self.areas[at].panels;
        self.panels.splice(start..start + old, panels);
        self.areas[at].panels = self.panels.len() - self.areas.iter().enumerate().filter(|(i, _)| *i != at).map(|(_, a)| a.panels).sum::<usize>();
        self
    }

    /// The same registry with the panels of every area not named in `areas` taken out: those areas keep their declared pages, which the host
    /// shows as "opens in the classic Settings". The shell uses this so a page never shows the fake data of an area that has no real ports yet.
    pub fn keep_panels_of(self, areas: &[&str]) -> Registry {
        let names: Vec<&'static str> = self.areas.iter().map(|a| a.area).filter(|a| !areas.contains(a)).collect();
        names.into_iter().fold(self, |r, a| r.with_panels(a, Vec::new()))
    }

    pub fn areas(&self) -> &[AreaEntry] {
        &self.areas
    }

    pub fn panels(&self) -> &[Box<dyn SettingsPanel>] {
        &self.panels
    }

    pub fn panels_mut(&mut self) -> &mut [Box<dyn SettingsPanel>] {
        &mut self.panels
    }

    /// Every page name any area declares (panel or not), each once.
    pub fn declared_pages(&self) -> Vec<&'static str> {
        self.areas.iter().flat_map(|a| a.pages.iter().copied()).collect()
    }

    /// The panels a person with this role, in this mode, sees (their indexes, in registry order).
    pub fn visible(&self, is_admin: bool, cloud_mode: bool) -> Vec<usize> {
        (0..self.panels.len()).filter(|i| self.panels[*i].gate().allows(is_admin, cloud_mode)).collect()
    }

    /// The index of the panel with this id or alias.
    pub fn find(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.panels.iter().position(|p| p.id() == name || p.aliases().contains(&name))
    }

    /// The panels whose title, area or keywords contain every word of the query (case does not matter); an empty query finds all.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        (0..self.panels.len())
            .filter(|i| {
                let p = &self.panels[*i];
                let hay = format!("{} {} {} {}", p.title(), p.area(), p.group(), p.keywords()).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect()
    }

    /// Answer an `open` request: `tab:<id>` finds the panel by id or alias (or the area that declares the page); another item goes to the
    /// panel that lists it in `deep_links` (its prefix before `:` counts: `modelhost:abc` is answered by a panel that lists `modelhost:`).
    pub fn open(&mut self, req: &Open) -> Opened {
        match req {
            Open::Tab(id) => {
                if let Some(i) = self.find(id) {
                    return Opened::Panel(i);
                }
                match self.areas.iter().find(|a| a.pages.contains(&id.as_str())) {
                    Some(a) => Opened::Declared(a.area),
                    None => Opened::Unknown,
                }
            }
            // another app is the host's to forward, never a page of the registry
            Open::App(..) => Opened::Unknown,
            Open::Item(item) => {
                let key = item.split_once(':').map_or(item.as_str(), |(k, _)| k);
                let at = self.panels.iter().position(|p| p.deep_links().iter().any(|d| *d == item.as_str() ||d.trim_end_matches(':') == key));
                match at {
                    Some(i) => {
                        self.panels[i].open_item(item);
                        Opened::Panel(i)
                    }
                    None => Opened::Unknown,
                }
            }
        }
    }
}

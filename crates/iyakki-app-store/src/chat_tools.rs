//! The chat tools of STORE for what the SDK app's Installed, Settings, Publishers and Drivers pages do beyond the core's own `store_*` tools (rows F-SDK-1081, 1082, 1085, 1562, 1563): free reads of
//! what the person sees, and asking tools for everything that changes something. Each tool calls the function the screen's button calls, so the port's rules (the review first, the key
//! check before a store is added, administrators only for catalogs and keys) hold for the assistant too. The names start with `storeapp_` so they never meet the core's `store_*` names.
//!
//! A job (reading a store's key, reading a package) starts and answers on the heartbeat, as it does for the person: the tool says it started, and `storeapp_state` tells what came of it.
//! Adding a store and installing a package need two asks, the first to read and the second, after the fingerprint or the review has been seen, to go on.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::store::{DriverFrom, StoreJob};
use iyakki_ui_sdk::toolargs::Args;

use super::{Section, StoreApp, View};

const STR: &str = "{\"type\":\"string\"}";

fn schema(props: &[(&str, &str)], required: &[&str]) -> String {
    let p: Vec<String> = props.iter().map(|(k, t)| format!("\"{k}\":{t}")).collect();
    let r: Vec<String> = required.iter().map(|k| format!("\"{k}\"")).collect();
    format!("{{\"type\":\"object\",\"properties\":{{{}}},\"required\":[{}]}}", p.join(","), r.join(","))
}

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}".to_string();
    let key = schema(&[("id", STR)], &["id"]);
    vec![
        ToolSpec::new("storeapp_state", "What the Store app shows now: the page, the job that runs and what it said, the last message, a key check or review waiting for a yes", &none, false),
        ToolSpec::new("storeapp_org", "The person's own titles, tags and groups, and how the Installed list is arranged", &none, false),
        ToolSpec::new("storeapp_publishers", "The publishers of the catalogs with how far each is vouched for and how many apps they have", &none, false),
        ToolSpec::new("storeapp_drivers", "The drivers found for this machine with the state of each and how each is installed", &none, false),
        ToolSpec::new("storeapp_snapshots", "The copies of an installed item's data the store took before its updates, newest first (`id` is kind:name)", &key, false),
        ToolSpec::new("storeapp_job_cancel", "Stop the job that is reading a catalog, a package or a store's key (nothing is changed); an update that is being applied cannot be stopped", &none, false),
        ToolSpec::new("storeapp_title", "Give an installed or listed item a title of the person's own (`id` is kind:name; empty `title` takes it away). Only they see it", &schema(&[("id", STR), ("title", STR)], &["id", "title"]), true),
        ToolSpec::new("storeapp_tags", "Replace the tags of an item (`tags` separated by commas; empty takes them away)", &schema(&[("id", STR), ("tags", STR)], &["id", "tags"]), true),
        ToolSpec::new("storeapp_group", "Make, rename, delete, fold or recolour a group: `action` is make, rename, delete, fold or colour; `name` for make and rename, `group` (its id from storeapp_org) for the others", &schema(&[("action", STR), ("name", STR), ("group", STR)], &["action"]), true),
        ToolSpec::new("storeapp_move", "Put an item in a group (`group` is its id from storeapp_org; empty takes it out of every group)", &schema(&[("id", STR), ("group", STR)], &["id"]), true),
        ToolSpec::new("storeapp_order", "Put an installed item in an order inside its group (the list must be arranged by groups): `action` is up or down (one place), or place with `group` (its id from storeapp_org; empty is Ungrouped) and optionally `before` (an item of that group, `kind:name`; empty puts it last) (`id` is kind:name)", &schema(&[("id", STR), ("action", STR), ("group", STR), ("before", STR)], &["id", "action"]), true),
        ToolSpec::new("storeapp_view", "Arrange the Installed list: `view` is flat, groups, category, kind or source", &schema(&[("view", STR)], &["view"]), true),
        ToolSpec::new("storeapp_filter", "Narrow the lists: `what` is updates (on or off), tag, type, category or publisher; `value` is the choice or empty to clear it", &schema(&[("what", STR), ("value", STR)], &["what"]), false),
        ToolSpec::new("storeapp_rate", "Set the person's own private rating of an item: `stars` 0 to 5, an optional `comment`", &schema(&[("id", STR), ("stars", "{\"type\":\"integer\"}"), ("comment", STR)], &["id", "stars"]), true),
        ToolSpec::new("storeapp_probe", "Read a store from its web address and show its key's fingerprint (nothing is added yet; the person compares the fingerprint)", &schema(&[("address", STR), ("name", STR)], &["address"]), true),
        ToolSpec::new("storeapp_probe_confirm", "Add the store whose key check is on the screen, after the person compared the fingerprint with the one the store's owner gave them. Always asks", &none, true),
        ToolSpec::new("storeapp_sticks", "Look for stores on the mounted USB sticks and add them (administrators)", &none, true),
        ToolSpec::new("storeapp_publish_target", "Make a private catalog the place publishing goes to by default (`id` from store_settings; empty clears it) (administrators)", &schema(&[("id", STR)], &["id"]), true),
        ToolSpec::new("storeapp_install_file", "Read a package file (.iyp) and show its review; installing is then `storeapp_review_confirm`. `everyone` installs it for all accounts (administrators)", &schema(&[("path", STR), ("everyone", "{\"type\":\"boolean\"}")], &["path"]), true),
        ToolSpec::new("storeapp_review_confirm", "Install the package whose review is on the screen (the person has seen who vouches for it and what it asks for). Always asks", &none, true),
        ToolSpec::new("storeapp_review_cancel", "Leave the review that is on the screen without installing", &none, false),
        ToolSpec::new("storeapp_driver_install", "Install a driver pack for this machine: from the catalog it shows the review; from a folder give `folder`; the camera firmware needs `file` and `accepted` true", &schema(&[("id", STR), ("folder", STR), ("file", STR), ("accepted", "{\"type\":\"boolean\"}")], &["id"]), true),
        ToolSpec::new("storeapp_driver_remove", "Remove an installed driver pack (`id` from storeapp_drivers)", &key, true),
        ToolSpec::new("storeapp_licence", "Add a licence for a paid app: `source` is clipboard (what was copied), waiting (the one a seller's page left) or file with a `path`", &schema(&[("source", STR), ("path", STR)], &["source"]), true),
        ToolSpec::new("storeapp_buy", "Open the seller's own checkout page of a paid, locked app in the browser (IYAKKI never handles the payment)", &schema(&[("id", STR)], &["id"]), true),
        ToolSpec::new("storeapp_restore", "Put an installed item's data back as it was in one of its copies (`id` is kind:name, `snapshot` from storeapp_snapshots). What is there now is kept beside it, never deleted. Always asks", &schema(&[("id", STR), ("snapshot", STR)], &["id", "snapshot"]), true),
        ToolSpec::new("storeapp_open", "Open an installed app that opens somewhere (`id` is kind:name)", &key, false),
        ToolSpec::new("storeapp_setup", "Read the Setup page: `what` is cards (the building blocks with how each stands, their ids and buttons), hardware or services", &schema(&[("what", STR)], &[]), false),
        ToolSpec::new("storeapp_setup_press", "Press the one button of a Setup card (`id` from storeapp_setup). An install shows its plan first (nothing starts); a firmware pack shows its licence question; start or stop of k3s and a restart are asked for", &key, true),
        ToolSpec::new("storeapp_setup_extra", "Press one of a Setup card's extra buttons (`card` and `extra` from the [more: ...] part of storeapp_setup): the self-test of a toolkit, moving Ollama into the cluster, taking the voice pack away again, building the browser add-on here. A plan or a question is shown first (storeapp_setup_confirm starts it) (administrators)", &schema(&[("card", STR), ("extra", STR)], &["card", "extra"]), true),
        ToolSpec::new("storeapp_setup_plan", "Show the plan of installing everything recommended for this machine (`section` empty), or what is missing in one section (`section` is its id from storeapp_setup). Nothing starts until storeapp_setup_confirm", &schema(&[("section", STR)], &[]), true),
        ToolSpec::new("storeapp_setup_remove_plan", "Show what removing an installed Setup item does (what goes, what stays, what the data holds, what needs it); nothing is removed (`id` from storeapp_setup)", &key, false),
        ToolSpec::new("storeapp_setup_remove", "Remove the Setup item whose removal review is on the screen: the data is kept unless `delete_data` is true; what needs it is removed first only when `with_dependants` is true (administrators). Always asks", &schema(&[("id", STR), ("delete_data", "{\"type\":\"boolean\"}"), ("with_dependants", "{\"type\":\"boolean\"}")], &["id"]), true),
        ToolSpec::new("storeapp_setup_details", "The facts and technical details of one Setup card: size and time, licence, where it goes, what it needs and what needs it, how it stands, the same installer command (`id` from storeapp_setup)", &key, false),
        ToolSpec::new("storeapp_setup_filter", "Narrow the Setup cards like the search and the chips: `query` words, `show` is all, installed, missing, recommended or updates, `section` a section id from storeapp_setup (all three optional; empty clears)", &schema(&[("query", STR), ("show", STR), ("section", STR)], &[]), false),
        ToolSpec::new("storeapp_setup_clusters", "Open the page of the person's clusters and read it: which one the installs go to now and the others (nothing changes)", &none, false),
        ToolSpec::new("storeapp_setup_cluster_use", "Make a cluster the one Setup installs go to (`id` from storeapp_setup_clusters, whose page must be on the screen) (administrators; audited). Always asks", &key, true),
        ToolSpec::new("storeapp_setup_ai_all", "Show the AI tools the hardware profile hides (administrators; audited). Turning it off again is in Settings, Cloud mode", &none, true),
        ToolSpec::new("storeapp_setup_confirm", "Start the plan that is on the screen (the person has seen the steps in order and their sizes). Always asks", &none, true),
        ToolSpec::new("storeapp_setup_cancel", "Leave the plan that is on the screen without installing", &none, false),
        ToolSpec::new("storeapp_setup_licence", "Answer the vendor's licence of a firmware pack (`id`): `accepted` true records it and starts the pack; `folder` is the full path of a folder or stick with the files (empty downloads them); `route` is download, folder, received or link (the last two for the hardware firmware, from the other computer); `with_option` adds the NVIDIA firmware there. Always asks", &schema(&[("id", STR), ("accepted", "{\"type\":\"boolean\"}"), ("folder", STR), ("route", STR), ("with_option", "{\"type\":\"boolean\"}")], &["id", "accepted"]), true),
        ToolSpec::new("storeapp_setup_k3s", "Start or stop the managed k3s node (`start` true or false) (administrators)", &schema(&[("start", "{\"type\":\"boolean\"}")], &["start"]), true),
        ToolSpec::new("storeapp_setup_restart", "Restart the machine to finish a firmware install (administrators). Always asks", &none, true),
        ToolSpec::new("storeapp_setup_camera_download", "Delete what is kept of the camera firmware download; the installed firmware stays (administrators)", &none, true),
    ]
}

impl StoreApp {
    fn state_text(&self) -> String {
        let page = match &self.view {
            View::Browse => format!("the {} page", self.section.label()),
            View::InstalledItem(k) => format!("the page of installed item {k}"),
            View::Update(c) => format!("the update card of {} ({} to {})", c.title, c.from, c.to),
            View::Detail(id) => format!("the details of {id}"),
            View::Review(c, _) => format!("the install review of {} (waiting for a yes: storeapp_review_confirm installs, storeapp_review_cancel leaves)", c.title),
            View::Probe(p, _) => format!("the key check of {} ({}): fingerprint {}{} (waiting for the person to compare it: storeapp_probe_confirm adds the store)", p.name, p.address, p.fingerprint, if p.tls.is_empty() { String::new() } else { format!("; {}; the yes pins the key and this certificate", p.tls) }),
            View::Groups => "the group manager".to_string(),
            View::Driver(id) => format!("the page of driver {id}"),
            View::SetupDetails(d) => format!("the details of {}", d.title),
            View::SetupClusters(l) => format!("the page of the clusters installs can go to ({} listed; storeapp_setup_cluster_use changes it)", l.len()),
            View::SetupRemove(r) => format!("the removal review of {} (waiting for a yes: storeapp_setup_remove removes it, storeapp_setup_cancel leaves)", r.title),
            View::SetupPlan(p) => format!("the install plan \"{}\" (waiting for a yes: storeapp_setup_confirm starts it, storeapp_setup_cancel leaves)", p.title),
        };
        let mut out = vec![format!("Showing {page}.")];
        match &self.running {
            Some(r) => out.push(format!("Working: {}.{}", r.job.label(), self.job_line.as_ref().filter(|j| !j.line.is_empty()).map(|j| format!(" {}", j.line)).unwrap_or_default())),
            None => out.push("No job is running.".into()),
        }
        if let Some((m, ok)) = &self.msg {
            out.push(format!("Last message ({}): {m}", if *ok { "ok" } else { "problem" }));
        }
        out.join("\n")
    }

    fn org_text(&self) -> String {
        let o = &self.org;
        let mut out = vec![format!("The Installed list is arranged: {}.", super::org::view_label(&o.view))];
        for g in &o.groups {
            out.push(format!("Group {}: {} ({}){}", g.id, g.name, super::org::colour_name(g.colour), if g.collapsed { " (folded)" } else { "" }));
        }
        for (k, t) in &o.alias {
            out.push(format!("{k} is called {t}"));
        }
        for (k, t) in &o.tags {
            out.push(format!("{k} has tags {}", t.join(", ")));
        }
        for (k, g) in &o.assign {
            out.push(format!("{k} is in group {g}"));
        }
        for (g, v) in o.order.iter().filter(|(_, v)| !v.is_empty()) {
            out.push(format!("Order in {}: {}", if g == "-" { "Ungrouped" } else { g.as_str() }, v.join(", ")));
        }
        if out.len() == 1 {
            out.push("No titles, tags or groups of the person's own yet.".into());
        }
        out.join("\n")
    }

    /// What the page the tool changed said, as the answer of the tool; a refusal is the `Err`.
    fn said(&self, otherwise: &str) -> Result<String, String> {
        match &self.msg {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok(otherwise.to_string()),
        }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's button uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let id = args.str("id").unwrap_or("").to_string();
        self.msg = None;
        match tool {
            "storeapp_state" => {
                self.poll_job();
                Ok(self.state_text())
            }
            "storeapp_org" => {
                self.org = self.port.org();
                Ok(self.org_text())
            }
            "storeapp_publishers" => {
                self.publishers = self.port.publishers();
                if self.publishers.is_empty() {
                    return Ok("No publishers yet.".into());
                }
                Ok(self.publishers.iter().map(|p| format!("{}: {}, {} app(s)", p.name, p.trust.label(), p.apps)).collect::<Vec<_>>().join("\n"))
            }
            "storeapp_drivers" => {
                self.drivers = self.port.drivers();
                let mut out = vec![format!("Drivers for {}:", if self.drivers.machine.is_empty() { "this machine" } else { &self.drivers.machine })];
                for r in &self.drivers.rows {
                    let how = match r.from {
                        DriverFrom::Catalog => "from the catalog",
                        DriverFrom::Folder => "from a folder or stick",
                        DriverFrom::File => "from the manufacturer's file",
                        DriverFrom::Info => "information only",
                    };
                    out.push(format!("{}: {}, {} ({how})", r.id, r.title, r.status));
                }
                Ok(out.join("\n"))
            }
            "storeapp_job_cancel" => {
                self.cancel_job();
                self.said("Cancelled.")
            }
            "storeapp_title" => {
                let r = self.port.set_title(&id, args.str("title").unwrap_or(""));
                self.load();
                r
            }
            "storeapp_tags" => {
                let r = self.port.set_tags(&id, args.str("tags").unwrap_or(""));
                self.load();
                r
            }
            "storeapp_group" => {
                let name = args.str("name").unwrap_or("").to_string();
                let group = args.str("group").unwrap_or("").to_string();
                let r = match args.str("action") {
                    Some("make") => self.port.create_group(&name),
                    Some("rename") => self.port.rename_group(&group, &name),
                    Some("delete") => self.port.delete_group(&group),
                    Some("fold") => self.port.toggle_group(&group).map(|f| format!("The group is {}.", if f { "folded" } else { "open" })),
                    Some("colour") => self.port.recolour_group(&group),
                    _ => Err("`action` is make, rename, delete, fold or colour".into()),
                };
                self.load();
                r
            }
            "storeapp_move" => {
                let r = self.port.move_item(&id, args.str("group").unwrap_or(""));
                self.load();
                r
            }
            "storeapp_order" => {
                let key = self.installed_key_of(&id).ok_or("That item is not installed.")?;
                self.msg = None;
                match args.str("action") {
                    Some("up") => self.nudge_installed(&key, -1),
                    Some("down") => self.nudge_installed(&key, 1),
                    Some("place") => {
                        if self.org.view != "groups" {
                            return Err("Arrange the list by your groups first (storeapp_view).".into());
                        }
                        self.place_installed(&key, &id, args.str("group").unwrap_or(""), args.str("before").unwrap_or(""));
                    }
                    _ => return Err("`action` is up, down or place".into()),
                }
                self.said("Done.")
            }
            "storeapp_view" => {
                let r = self.port.set_org_view(args.str("view").unwrap_or(""));
                self.load();
                r
            }
            "storeapp_filter" => {
                let value = args.str("value").unwrap_or("").to_string();
                match args.str("what") {
                    Some("updates") => self.inst_updates = args.bool("on").unwrap_or(value != "off"),
                    Some("tag") => self.inst_tag = (!value.is_empty()).then_some(value),
                    Some("type") => {
                        self.inst_type = iyakki_ui_sdk::store::TYPE_LABELS.iter().position(|t| t.eq_ignore_ascii_case(&value));
                        if !value.is_empty() && self.inst_type.is_none() {
                            return Err("`value` is one of Skills, MCP, CLI, Apps, Extensions, Drivers".into());
                        }
                    }
                    Some("category") => self.category = (!value.is_empty()).then_some(value),
                    Some("publisher") => self.publisher_pick = (!value.is_empty()).then_some(value),
                    _ => return Err("`what` is updates, tag, type, category or publisher".into()),
                }
                self.load();
                self.rebuild_installed();
                Ok("The lists are narrowed.".into())
            }
            "storeapp_rate" => {
                let stars = args.uint("stars").unwrap_or(0).min(255) as u8;
                let r = self.port.set_rating(&id, stars, args.str("comment").unwrap_or(""));
                self.rating = self.port.rating(&id);
                r
            }
            "storeapp_probe" => {
                self.probe_name = args.str("name").unwrap_or("").to_string();
                self.start_job(StoreJob::Probe { address: args.str("address").unwrap_or("").to_string() }, false);
                match &self.msg {
                    Some((t, false)) => Err(t.clone()),
                    _ if matches!(self.view, View::Probe(..)) => Ok(self.state_text()),
                    _ => Ok("Reading the store's key. Ask storeapp_state for the fingerprint when it is read.".into()),
                }
            }
            "storeapp_probe_confirm" => {
                if !matches!(self.view, View::Probe(..)) {
                    return Err("No key check is on the screen. Read a store first with storeapp_probe.".into());
                }
                self.confirm_probe();
                self.said("Added.")
            }
            "storeapp_sticks" => {
                self.show_section(Section::Settings);
                match self.port.find_sticks() {
                    Ok(m) => {
                        self.load();
                        Ok(m)
                    }
                    Err(e) => Err(e),
                }
            }
            "storeapp_publish_target" => {
                let r = self.port.set_publish_target(&id);
                self.load();
                r
            }
            "storeapp_install_file" => {
                self.start_job(StoreJob::ReviewFile { path: args.str("path").unwrap_or("").to_string(), everyone: args.bool("everyone").unwrap_or(false) }, false);
                match &self.msg {
                    Some((t, false)) => Err(t.clone()),
                    _ => Ok(self.state_text()),
                }
            }
            "storeapp_review_confirm" => {
                if !matches!(self.view, View::Review(..)) {
                    return Err("No review is on the screen. Nothing is installed without one.".into());
                }
                self.confirm_install();
                self.said("Installed.")
            }
            "storeapp_review_cancel" => {
                if matches!(self.view, View::Review(..)) {
                    self.leave_review(Some("Nothing was installed."));
                }
                Ok("Nothing was installed.".into())
            }
            "storeapp_driver_install" => {
                self.drivers = self.port.drivers();
                let Some(row) = self.drivers.rows.iter().find(|r| r.id == id).cloned() else { return Err("That driver pack is not here. Use storeapp_drivers.".into()) };
                match row.from {
                    DriverFrom::Catalog => self.install_driver(&id),
                    DriverFrom::Folder => self.start_job(StoreJob::ReviewDriverFolder { id: id.clone(), dir: args.str("folder").unwrap_or("").to_string() }, false),
                    DriverFrom::File => self.start_job(StoreJob::ReviewDriverFile { id: id.clone(), path: args.str("file").unwrap_or("").to_string(), accepted: args.bool("accepted").unwrap_or(false) }, false),
                    DriverFrom::Info => return Err(format!("{} is for information only: there is nothing to install.", row.title)),
                }
                match &self.msg {
                    Some((t, false)) => Err(t.clone()),
                    _ => Ok(self.state_text()),
                }
            }
            "storeapp_snapshots" => {
                self.load_snaps(&id);
                if self.snaps.is_empty() {
                    return Ok("No copy of its data: the store takes one before an update when the item keeps data.".into());
                }
                Ok(self.snaps.iter().map(|s| format!("{}: {} file(s), {} bytes", s.id, s.files, s.bytes)).collect::<Vec<_>>().join("\n"))
            }
            "storeapp_restore" => {
                let r = self.port.restore_data(&id, args.str("snapshot").unwrap_or(""));
                self.load();
                self.load_snaps(&id);
                r
            }
            "storeapp_driver_remove" => {
                let r = self.port.remove_driver(&id);
                self.load();
                r
            }
            "storeapp_licence" => {
                let r = match args.str("source") {
                    Some("clipboard") => self.port.add_licence_clipboard(),
                    Some("waiting") => self.port.add_licence_waiting(),
                    Some("file") => self.port.add_licence(args.str("path").unwrap_or("")),
                    _ => Err("`source` is clipboard, waiting or file".into()),
                };
                self.load();
                r
            }
            "storeapp_buy" => {
                let Some((kind, name)) = id.split_once(':') else { return Err("`id` is kind:name".into()) };
                let url = self.port.buy_url(kind, name)?;
                self.request = Some(("browser".into(), url));
                Ok("The seller's checkout page is opening in the browser. IYAKKI never sees the payment.".into())
            }
            "storeapp_open" => {
                self.load_installed_now();
                let Some(it) = self.installed().iter().find(|i| i.id() == id).cloned() else { return Err("That is not installed.".into()) };
                match it.open {
                    Some(o) => {
                        self.request = Some(o);
                        Ok(format!("Opening {}.", it.title))
                    }
                    None => Err(format!("There is nowhere to open {} from your account.", it.title)),
                }
            }
            "storeapp_setup" => super::setup::setup_text(self, args.str("what").unwrap_or("")),
            "storeapp_setup_press" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.show_section(Section::Setup);
                self.msg = None;
                self.setup_press(&id);
                match (&self.msg, &self.view) {
                    (Some((t, false)), _) => Err(t.clone()),
                    (_, View::SetupPlan(_)) => Ok(self.state_text()),
                    _ => self.said("Done."),
                }
            }
            "storeapp_setup_plan" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                let section = args.str("section").unwrap_or("").to_string();
                if section.is_empty() {
                    self.setup_plan_recommended();
                } else {
                    self.setup_plan_named(&section);
                }
                match (&self.msg, &self.view) {
                    (Some((t, false)), _) => Err(t.clone()),
                    _ => Ok(self.state_text()),
                }
            }
            "storeapp_setup_confirm" => {
                if !matches!(self.view, View::SetupPlan(_)) {
                    return Err("No install plan is on the screen. Nothing is installed without one: use storeapp_setup_press or storeapp_setup_plan first.".into());
                }
                self.confirm_plan();
                self.said("Started.")
            }
            "storeapp_setup_cancel" => {
                if matches!(self.view, View::SetupPlan(_)) {
                    self.leave_plan(Some("Nothing was installed."));
                }
                if matches!(self.view, View::SetupRemove(_)) {
                    self.scroll.to_top();
                    self.view = View::Browse;
                    self.load_setup();
                    return Ok("Nothing was removed.".into());
                }
                Ok("Nothing was installed.".into())
            }
            "storeapp_setup_details" => {
                let port = self.setup.as_mut().ok_or("This computer has no Setup page.")?;
                let d = port.details(&id)?;
                let mut out = vec![format!("{}: {}", d.title, d.about)];
                if !d.recommended.is_empty() {
                    out.push(format!("Recommended: {}", d.recommended));
                }
                out.extend(d.rows.iter().map(|(k, v)| format!("{k}: {v}")));
                out.extend(d.notes.iter().map(|(t, bad)| format!("{}{t}", if *bad { "Problem: " } else { "Note: " })));
                Ok(out.join("\n"))
            }
            "storeapp_setup_filter" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.show_setup_tab(super::SetupTab::Software);
                let show = super::SetupFilter::parse(args.str("show").unwrap_or("")).ok_or("`show` is all, installed, missing, recommended or updates")?;
                self.setup_narrow(args.str("query").unwrap_or(""), show, args.str("section").unwrap_or(""))
            }
            "storeapp_setup_clusters" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.show_section(Section::Setup);
                self.msg = None;
                self.setup_clusters();
                match &self.view {
                    View::SetupClusters(list) => Ok(list.iter().map(|c| format!("{}: {} ({}, {}){}", c.id, c.name, c.kind, c.state, if c.active { " [in use]" } else { "" })).collect::<Vec<_>>().join("\n")),
                    _ => match &self.msg {
                        Some((t, _)) => Err(t.clone()),
                        None => Err("This computer has one cluster: there is nothing to choose.".into()),
                    },
                }
            }
            "storeapp_setup_cluster_use" => {
                if !matches!(&self.view, View::SetupClusters(l) if l.iter().any(|c| c.id == id)) {
                    return Err("The page of the clusters is not on the screen with that cluster. Nothing is changed without it: use storeapp_setup_clusters first.".into());
                }
                self.msg = None;
                self.use_cluster_now(&id, "");
                match &self.msg {
                    Some((t, false)) => Err(t.clone()),
                    Some((t, true)) => Ok(t.clone()),
                    None => self.said("Done."),
                }
            }
            "storeapp_setup_ai_all" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.setup_show_all_ai();
                self.said("Done.")
            }
            "storeapp_setup_extra" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.show_section(Section::Setup);
                self.msg = None;
                let (card, extra) = (args.str("card").unwrap_or("").to_string(), args.str("extra").unwrap_or("").to_string());
                self.setup_act(&card, &extra);
                match (&self.msg, &self.view) {
                    (Some((t, false)), _) => Err(t.clone()),
                    (_, View::SetupPlan(_)) => Ok(self.state_text()),
                    _ => self.said("Done."),
                }
            }
            "storeapp_setup_remove_plan" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.show_section(Section::Setup);
                self.msg = None;
                self.setup_plan_remove(&id);
                match (&self.msg, &self.view) {
                    (Some((t, false)), _) => Err(t.clone()),
                    (_, View::SetupRemove(_)) => Ok(self.state_text()),
                    _ => self.said("Nothing to show."),
                }
            }
            "storeapp_setup_remove" => {
                let reviewed = matches!(&self.view, View::SetupRemove(r) if r.id == id);
                if !reviewed {
                    return Err("The review of what removing it does is not on the screen. Nothing is removed without it: use storeapp_setup_remove_plan first.".into());
                }
                self.setup_rm = (args.bool("delete_data").unwrap_or(false), args.bool("with_dependants").unwrap_or(false));
                let (d, w) = self.setup_rm;
                self.setup_remove_now(&id, d, w);
                self.said("Removed.")
            }
            "storeapp_setup_licence" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                if !args.bool("accepted").unwrap_or(false) {
                    return Err("The licence was not accepted: nothing was downloaded or installed.".into());
                }
                let folder = args.str("folder").unwrap_or("").to_string();
                let r = self.setup_accept(&id, args.str("route").unwrap_or(""), &folder, args.bool("with_option").unwrap_or(false));
                self.load_setup();
                r
            }
            "storeapp_setup_k3s" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.setup_k3s(args.bool("start").unwrap_or(true));
                self.said("Done.")
            }
            "storeapp_setup_restart" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                let r = self.setup_restart_direct();
                self.load_setup();
                r
            }
            "storeapp_setup_camera_download" => {
                if !self.has_setup() {
                    return Err("This computer has no Setup page.".into());
                }
                self.setup_delete_camera();
                self.said("Done.")
            }
            _ => Err(format!("STORE has no tool named {tool}.")),
        }
    }

    /// Read the installed list whatever page is open (a tool may name an item the page does not show).
    fn load_installed_now(&mut self) {
        self.inst = self.port.installed();
    }
}

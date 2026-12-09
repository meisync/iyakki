//! The real port of the `browser` Settings area: the area crate's one [`BrowserPort`](p::BrowserPort) over the old Browser page's port object
//! (`BrowserSettingsPort`, itself over the person's browser file, the block lists, the bad-site list, the profile store, the page cache and the header rules) and the
//! same small functions the classic page called (`browser_config`, `browser_block`, `browser_badsites`, `browser_media`, `browser_speed`, `browser_tuning`,
//! `proxyset`, the graphics and acceleration policies). Every change goes through the very function the old key called, so its checks and its refusals are the old
//! page's own. The panel writes the audit line; no adapter audits for it.
//!
//! Slow work stays off the page: a filter-list job runs on the old module's own job (its state comes back in the next read), and the certificate probe runs on one
//! [`Worker`](super::jobs::Worker) whose answer comes back in the next read, too. A header value travels only as a [`Secret`](p::Secret) to the old rule store.

use std::sync::Mutex;

use iyakki_app_settings_browser::ports::{self as p, HeaderRule, Item, Secret, Snapshot};
use iyakki_proxy::proxyset;
use iyakki_shared::browserdev::{self, DevicePrefs};
use iyakki_shared::profilepolicy::{clean_site, Policy, MAX_SITES};
use iyakki_shared::profilestore::Status;
use iyakki_web::net::CacheSize;
use iyakki_web::SearchEngine;

use super::jobs::Worker;
use super::{Env, CLASSIC};
use crate::apps::browser_badsites as bs;
use crate::apps::browser_block as bb;
use crate::apps::browser_config::{self as bc, cap_words, VIDEO_CAPS};
use crate::apps::browser_tuning as bt;

/// The real port of the area, for this person.
pub(crate) fn ports(env: &Env) -> Box<dyn p::BrowserPort> {
    Box::new(RealBrowser::new(env))
}

const STEPS: [u32; 5] = [0, 5, 10, 30, 60];
const CACHES: [CacheSize; 3] = [CacheSize::Auto, CacheSize::Large, CacheSize::Small];

pub(crate) struct RealBrowser {
    env: Env,
    cert: Worker<Result<Vec<String>, String>>,
    cert_lines: Mutex<Vec<String>>,
}

impl p::AreaPort for RealBrowser {
    fn is_admin(&self) -> bool {
        self.env.admin
    }
    fn audit(&self, action: &str, detail: &str) {
        self.env.audit(action, detail);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn parse_sites(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split([',', ' ', '\n', ';']).map(str::trim).filter(|w| !w.is_empty()) {
        let s = clean_site(w)?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if out.len() > MAX_SITES {
        return Err(format!("at most {MAX_SITES} sites"));
    }
    out.sort();
    Ok(out)
}

/// The typed address of a certificate check as (host, port); anything else is refused with the reason.
fn cert_target(text: &str) -> Result<(String, u16), String> {
    let t = text.trim().trim_start_matches("https://").trim_end_matches('/').trim_end_matches('.');
    let (host, port) = match t.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok().filter(|p| *p > 0).ok_or("The port must be 1 to 65535")?),
        None => (t, 443),
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')) {
        return Err("That is not a site name (write it like www.example.org)".into());
    }
    Ok((host, port))
}

/// F-BROX-24: the words under the acceleration switch: the person's own verdict, and (when it is on) a line for each part of the card's work as
/// the core read it from the machine, so a part that is off says why (no video driver, no libraries).
pub(super) fn accel_help(allowed: bool, why: &str, parts: &[String]) -> String {
    if !allowed {
        return format!("Now: off, {why}");
    }
    let mut t = "Now: on where the computer has a working graphics card.".to_string();
    if !parts.is_empty() {
        t.push_str(&format!(" On this computer: {}.", parts.join("; ")));
    }
    t
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

impl RealBrowser {
    pub(crate) fn new(env: &Env) -> RealBrowser {
        RealBrowser { env: env.clone(), cert: Worker::default(), cert_lines: Mutex::new(Vec::new()) }
    }

    fn pb(&self) -> &dyn crate::apps::settings::browser_port::BrowserSettingsPort {
        &*self.env.browser
    }

    fn need_admin(&self, what: &str) -> Result<(), String> {
        if self.env.admin {
            Ok(())
        } else {
            Err(format!("Only an administrator changes {what}."))
        }
    }

    fn webaccel_dir(&self) -> std::path::PathBuf {
        self.pb().data_root().join("web-profile")
    }

    fn hidden_devices(&self) -> (DevicePrefs, Vec<(&'static str, String, String)>) {
        let pb = self.pb();
        let prefs = DevicePrefs::load(&crate::apps::browser_media::devprefs_path(pb));
        let cams = crate::hostdev::cams(crate::host());
        let mics = crate::hostdev::mics(crate::host());
        let rows = prefs.hidden_rows(&cams, &mics);
        (prefs, rows)
    }

    fn start_block_job(&self, job: bb::Job, started: &str) -> Result<String, String> {
        let pb = self.pb();
        if bb::start_job(bb::lists_dir(pb), bb::source(pb), job) {
            Ok(started.to_string())
        } else {
            Err("A list job is already running.".into())
        }
    }

    fn policy_save(&self, pol: &Policy) -> Result<(), String> {
        pol.save(self.pb().data_root(), self.pb().acting_user())
    }

    fn rule(r: iyakki_shared::browserheaders::HeaderRule) -> HeaderRule {
        HeaderRule { id: r.id, name: r.name, header: r.header, domains: r.domains, prefix: r.prefix, path_regex: r.path_regex, enabled: r.enabled, ack: r.ack }
    }

    fn old_rule(r: &HeaderRule) -> iyakki_shared::browserheaders::HeaderRule {
        iyakki_shared::browserheaders::HeaderRule { id: String::new(), name: r.name.clone(), header: r.header.clone(), domains: r.domains.clone(), prefix: r.prefix.clone(), path_regex: r.path_regex.clone(), enabled: r.enabled, ack: r.ack }
    }
}

impl p::BrowserPort for RealBrowser {
    fn read(&self) -> Snapshot {
        let pb = self.pb();
        let mut s = Snapshot::default();
        let c = bc::load(pb);
        for (k, v) in [("js_all", c.js_all), ("images", c.images), ("styles", c.styles), ("cookies", c.cookies), ("keep_signed_in", c.keep_signed_in), ("reopen_session", c.reopen_session), ("smooth", c.smooth)] {
            s.switch(k, v);
        }
        // graphics
        let st = pb.agent().web_graphics().status(pb.data_root());
        s.text("gfx.title", &format!("Graphics: {}", st.line));
        let mut help = st.detail.clone();
        if !self.env.admin {
            help.push_str(" An administrator changes this.");
        } else if let Some(why) = &st.read_only {
            help = why.clone();
        }
        s.text("gfx.help", &help);
        s.text("gfx.fallback", if st.fallback && self.env.admin && st.read_only.is_none() { "1" } else { "" });
        let (pol, _) = iyakki_shared::webaccel::load(&self.webaccel_dir());
        let me = iyakki_shared::webengine::safe_name(pb.acting_user());
        let v = pol.verdict(&me, "");
        s.switch("accel_me", !pol.people.get(&me).is_some_and(|x| x.off));
        s.text("accel_me.help", &accel_help(v.allowed, &v.why, &st.accel_parts));
        s.switch("accel_all", !pol.admin_off);
        // hidden cameras and microphones
        let (_, rows) = self.hidden_devices();
        s.lines("dev.hidden", rows.into_iter().map(|(kind, id, label)| (format!("{kind}|{id}"), format!("{label}: {kind}, no page can see or use it"))).collect());
        // search and short words
        s.choice("search", &SearchEngine::ALL.map(|e| e.name()), SearchEngine::ALL.iter().position(|e| *e == c.search).unwrap_or(0));
        s.text(
            "short.help",
            &if c.short_words.is_empty() { "Short words of your own: none yet (Add short word adds one).".to_string() } else { format!("Your short words: {}.", c.short_words.keys().take(8).cloned().collect::<Vec<_>>().join(", ")) },
        );
        // the assistant in the browser
        let pol_b = pb.acting_policy();
        let (t, h) = match pol_b.browser_agent {
            iyakki_sec::policy::BrowserAgent::Off => ("Off for your account".to_string(), "The assistant cannot use your browser. An administrator can change this in Users.".to_string()),
            iyakki_sec::policy::BrowserAgent::ReadOnly => ("Read-only".to_string(), "The assistant can open pages in your browser, read them, take pictures and scroll, after you allow each site once. It cannot click or type.".to_string()),
            iyakki_sec::policy::BrowserAgent::Interactive => ("Read, click and type, with your approval".to_string(), format!("The assistant asks you before it acts on a site. Payments, deletions and sign-in codes are always yours. At most {} actions and {} minutes per request.", pol_b.browser_max_actions, pol_b.browser_max_minutes)),
        };
        s.text("agent.title", &t);
        s.text("agent.help", &h);
        // ads and trackers
        let bcfg = bb::load(pb);
        let lists = bb::store(pb).list();
        let (blocked, checked) = iyakki_web::blocker_state::Filter::global().totals();
        let blocker = iyakki_web::blocker_state::Filter::global().blocker();
        let bst = blocker.stats();
        let state = if !bcfg.enabled { "Blocking is off".to_string() } else if lists.is_empty() { "On, but no list yet: nothing is blocked".to_string() } else { format!("On: {} rules, {} blocked so far", bst.blocking + bst.exceptions + bst.cosmetic, blocked) };
        s.switch("block", bcfg.enabled);
        s.text("block.help", &format!("{state}. Lists are other people's work with their own licences, downloaded only when you press a button. A page is never blocked silently. {checked} requests checked since start."));
        let now = bb::now_secs();
        s.lines("block.lists", lists.iter().map(|m| (m.id.clone(), format!("{}{}: {} rules \u{b7} {} \u{b7} sha256 {}\u{2026} \u{b7} licence {} \u{b7} from {}", m.name, if m.enabled { "" } else { " (off)" }, m.rules, bb::ago(m.updated, now), &m.hash[..m.hash.len().min(12)], m.licence, iyakki_sec::url_host(&m.url).unwrap_or_else(|| "a file you chose".into())))).collect());
        let job = bb::job_status();
        if !job.is_empty() {
            s.text("job.help", &job);
        }
        // speed and memory
        s.choice("cache", &CACHES.map(|z| z.label()), CACHES.iter().position(|z| *z == c.cache).unwrap_or(0));
        let b = crate::apps::browser_speed::budget_for(c.cache, &pb.machine());
        s.text("cache.help", &format!("Right now: up to {} in memory and {} on disk.", iyakki_web::net::human(b.mem), iyakki_web::net::human(b.disk)));
        s.lines("speed.numbers", crate::apps::browser_speed::numbers(pb.web_cache_stats(), iyakki_web::net::snapshot()).into_iter().enumerate().map(|(i, (t, x))| (i.to_string(), format!("{t}: {x}"))).collect());
        // developer tools
        let dt = pb.devtools();
        let on = dt.enabled(pb.acting_user());
        s.switch("devtools", on);
        if on {
            let sum = dt.summary(pb.acting_user());
            s.text("devtools.help", &format!("Now: {} failed request(s), {} console error(s) on the current page.", sum.failed, sum.console_errors));
        }
        // protect
        let ps = pb.profile_status();
        s.switch("protect", ps != Status::Off);
        s.text("protect.help", &format!("Now: {}.", ps.text()));
        // certificate
        if let Some(r) = self.cert.take() {
            *lock(&self.cert_lines) = match r.and_then(|x| x) {
                Ok(l) => l,
                Err(e) => vec![e],
            };
        }
        if let Some(w) = self.cert.busy() {
            s.text("job.help", &w);
        }
        s.lines("cert.result", lock(&self.cert_lines).iter().enumerate().map(|(i, l)| (i.to_string(), l.clone())).collect());
        // known-bad sites
        let n = bs::load_list(pb).len();
        s.switch("bad", bs::enabled(pb));
        s.text("bad.help", &format!("Now: {n} site{}.", if n == 1 { "" } else { "s" }));
        // proxy
        let proxy = proxyset::text(pb.data_root());
        s.text("proxy.help", &format!("Now: {}.", if proxy.is_empty() { "none (direct)" } else { &proxy }));
        s.text("proxy.value", &proxy);
        // video and sound
        let caps: Vec<String> = VIDEO_CAPS.iter().map(|h| cap_words(*h)).collect();
        s.put("video_cap", Item::Choice(caps, VIDEO_CAPS.iter().position(|h| *h == c.video_max_height).unwrap_or(0)));
        s.switch("codecs", c.codecs);
        s.switch("hwdecode", bt::load(pb));
        // what is kept of protected browser data
        let pol_p = Policy::load(pb.data_root(), pb.acting_user());
        s.put("writeback", Item::Choice(STEPS.iter().map(|m| if *m == 0 { "Off".to_string() } else { format!("every {m} minutes while it changes") }).collect(), STEPS.iter().position(|m| *m == pol_p.checkpoint_minutes).unwrap_or(0)));
        s.switch("lock_seal", pol_p.lock_seal);
        s.switch("clear_cookies", pol_p.clear_cookies_on_exit);
        let words = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.join(", ") };
        s.text("choices.never.help", &words(&pol_p.never_persist));
        s.text("choices.clear.help", &words(&pol_p.clear_sites_on_exit));
        s.text("choices.never.value", &pol_p.never_persist.join(", "));
        s.text("choices.clear.value", &pol_p.clear_sites_on_exit.join(", "));
        // sites
        s.lines("js.sites", c.js_sites.iter().map(|h| (h.clone(), format!("{h}: scripts allowed"))).collect());
        let perms = crate::apps::browser_media::load(pb);
        s.lines("media.sites", perms.list().into_iter().map(|(h, what)| { let note = perms.device_note(&h); (h, if note.is_empty() { what } else { format!("{what} \u{b7} {note}") }) }).collect());
        let (t, h) = iyakki_shared::avaddon::settings_text(&pb.agent().avaddon().detect(pb.data_root()));
        s.text("addon.title", &t);
        s.text("addon.help", &h);
        s
    }

    fn set(&self, key: &str, value: usize) -> Result<String, String> {
        let pb = self.pb();
        let on = value != 0;
        let mut c = bc::load(pb);
        let said = match key {
            "js_all" => {
                c.js_all = on;
                if on {
                    iyakki_js::warm_up();
                }
                format!("Scripts on every site: {}.", on_off(on))
            }
            "images" => {
                c.images = on;
                format!("Pictures: {}.", on_off(on))
            }
            "styles" => {
                c.styles = on;
                format!("Style sheets: {}.", on_off(on))
            }
            "cookies" => {
                c.cookies = on;
                format!("Cookies: {}.", on_off(on))
            }
            "keep_signed_in" => {
                c.keep_signed_in = on;
                format!("Keep me signed in on websites: {}.", on_off(on))
            }
            "reopen_session" => {
                c.reopen_session = on;
                format!("Reopen my browser where I left off: {}.", on_off(on))
            }
            "smooth" => {
                c.smooth = on;
                format!("Smooth pages: {}.", on_off(on))
            }
            "search" => {
                c.search = *SearchEngine::ALL.get(value).ok_or("There is no such search engine.")?;
                format!("Search engine: {}.", c.search.name())
            }
            "cache" => {
                c.cache = *CACHES.get(value).ok_or("There is no such size.")?;
                format!("Cache size: {}.", c.cache.label())
            }
            "video_cap" => {
                c.video_max_height = *VIDEO_CAPS.get(value).ok_or("There is no such choice.")?;
                format!("Video quality: {}.", cap_words(c.video_max_height))
            }
            "codecs" => {
                c.codecs = on;
                format!("Audio and video add-on decoders: {}.", if on { "allowed" } else { "off" })
            }
            "devtools" => {
                pb.devtools().set_enabled(pb.acting_user(), on);
                return Ok(format!("Developer tools for the chat agent: {}.", on_off(on)));
            }
            "hwdecode" => {
                self.need_admin("hardware video decoding")?;
                bt::set(pb, on)?;
                return Ok(format!("Hardware video decoding: {}. It applies the next time the web engine starts.", bt::words(on)));
            }
            "block" => {
                let mut b = bb::load(pb);
                b.enabled = on;
                bb::save(pb, &b);
                bb::apply(pb);
                return Ok(format!("Block ads and trackers: {}.", on_off(on)));
            }
            "bad" => {
                bs::set_enabled(pb, on);
                return Ok(format!("The known-bad site list is {}.", on_off(on)));
            }
            "protect" => return if on { pb.profile_protect() } else { pb.profile_unprotect() },
            "accel_me" | "accel_all" => {
                let dir = self.webaccel_dir();
                let (mut pol, _) = iyakki_shared::webaccel::load(&dir);
                let what = if key == "accel_all" {
                    self.need_admin("this for the whole computer")?;
                    pol.set_admin_off(!on);
                    format!("Browser graphics acceleration {} for the computer", on_off(on))
                } else {
                    let me = iyakki_shared::webengine::safe_name(pb.acting_user());
                    pol.set_person_off(&me, !on);
                    format!("Browser graphics acceleration {} for the person", on_off(on))
                };
                iyakki_shared::webaccel::save(&dir, &pol)?;
                return Ok(format!("{what}. It applies the next time the browser engine starts."));
            }
            "writeback" | "lock_seal" | "clear_cookies" => {
                let mut pol = Policy::load(pb.data_root(), pb.acting_user());
                let said = match key {
                    "writeback" => {
                        pol.checkpoint_minutes = *STEPS.get(value).ok_or("There is no such choice.")?;
                        if pol.checkpoint_minutes == 0 { "Write back: off.".to_string() } else { format!("Write back every {} minutes.", pol.checkpoint_minutes) }
                    }
                    "lock_seal" => {
                        pol.lock_seal = on;
                        format!("Seal at the lock screen: {}.", on_off(on))
                    }
                    _ => {
                        pol.clear_cookies_on_exit = on;
                        format!("Cookies left out at sign-out: {}.", if on { "yes" } else { "no" })
                    }
                };
                self.policy_save(&pol)?;
                return Ok(said);
            }
            other => return Err(format!("There is no setting {other}.")),
        };
        bc::save(pb, &c);
        if key == "cache" {
            crate::apps::browser_speed::refresh_now();
        }
        Ok(said)
    }

    fn run(&self, id: &str) -> Result<String, String> {
        let pb = self.pb();
        match id {
            "gfx_change" => {
                self.need_admin("the browser's graphics mode")?;
                let next = pb.agent().web_graphics().load_mode(pb.data_root()).0.next();
                pb.agent().web_graphics().set_mode(pb.data_root(), next)?;
                Ok(format!("Browser graphics: {}. It applies the next time the browser engine starts.", next.label()))
            }
            "gfx_retry" => {
                self.need_admin("the browser's graphics mode")?;
                let st = pb.agent().web_graphics().status(pb.data_root());
                pb.agent().web_graphics().try_hardware_again(pb.data_root(), &st.gpu)?;
                Ok("Browser graphics: trying the graphics card again. It applies the next time the browser engine starts.".into())
            }
            "block_dl" => self.start_block_job(bb::Job::DownloadStandard, "Downloading EasyList and EasyPrivacy from easylist.to..."),
            "block_ub" => self.start_block_job(bb::Job::AddKnown("ublock-filters".into()), "Downloading uBlock filters from raw.githubusercontent.com..."),
            "block_up" => self.start_block_job(bb::Job::UpdateAll, "Updating the lists..."),
            "block_rm" => {
                let store = bb::store(pb);
                let n = store.list().len();
                for m in store.list() {
                    store.remove(&m.id);
                }
                bb::forget_loaded();
                bb::apply(pb);
                Ok(if n == 0 { "There were no lists.".to_string() } else { format!("Removed {n} list{}.", if n == 1 { "" } else { "s" }) })
            }
            "cache_clear" => {
                pb.web_cache_clear();
                Ok("The page cache is empty.".into())
            }
            "clear_data" => iyakki_chatrun::apps::browser_clear::clear_all(pb),
            "reset_data" => Ok(pb.profile_reset()),
            "js_forget" => {
                let mut c = bc::load(pb);
                c.js_sites.clear();
                bc::save(pb, &c);
                Ok("Forgot the sites allowed to run scripts.".into())
            }
            other => match other.strip_prefix("dev_use:") {
                Some(line) => {
                    let (kind, did) = line.split_once('|').ok_or("That device is gone.")?;
                    let (mut prefs, rows) = self.hidden_devices();
                    let label = rows.iter().find(|(k, i, _)| *k == kind && i == did).map(|(_, _, l)| l.clone()).ok_or("That device is not hidden any more.")?;
                    if kind == "camera" {
                        prefs.show_cam(did);
                    } else {
                        prefs.show_mic(did);
                    }
                    prefs.save(&crate::apps::browser_media::devprefs_path(pb)).map_err(|e| format!("Could not save the choice: {e}"))?;
                    browserdev::share_all(&pb.agent().voicedesk_mic_share_dir(), &prefs, &prefs.cam, &pb.voice_mic());
                    Ok(format!("Pages can use the {kind} \"{label}\" again."))
                }
                None => Err(CLASSIC.into()),
            },
        }
    }

    fn submit(&self, id: &str, a: &[String]) -> Result<String, String> {
        let pb = self.pb();
        let f = |n: usize| a.get(n).map(|s| s.trim().to_string()).unwrap_or_default();
        match id {
            "short_add" | "short_remove" => {
                let mut c = bc::load(pb);
                let word = f(0).to_ascii_lowercase();
                let what = if id == "short_add" {
                    let template = f(1);
                    bc::valid_short_word(&word, &template)?;
                    if c.short_words.len() >= iyakki_shared::browsershort::MAX_WORDS && !c.short_words.contains_key(&word) {
                        return Err(format!("At most {} short words.", iyakki_shared::browsershort::MAX_WORDS));
                    }
                    c.short_words.insert(word.clone(), template);
                    format!("Short word {word} saved.")
                } else {
                    if c.short_words.remove(&word).is_none() {
                        return Err(format!("You have no short word {word} (the built-in ones cannot be removed)."));
                    }
                    format!("Short word {word} removed.")
                };
                bc::save(pb, &c);
                Ok(what)
            }
            "block_url" => {
                let u = f(0);
                if !(u.starts_with("https://") || u.starts_with("http://")) {
                    return Err("The address must start with https://".into());
                }
                self.start_block_job(bb::Job::AddUrl(u), "Downloading the list...")
            }
            "block_file" => {
                let file = f(0);
                if file.is_empty() {
                    return Err("Choose a file.".into());
                }
                let path = std::path::PathBuf::from(&file);
                if !path.is_file() {
                    return Err("That file does not exist.".into());
                }
                self.start_block_job(bb::Job::AddFile(path), "Reading the list file...")
            }
            "cert_check" => {
                let (host, port) = cert_target(&f(0))?;
                if !pb.acting_policy().allows_host(&host) {
                    return Err(format!("Your account may not open pages from {host}."));
                }
                self.cert.start("Reading the certificate", move || crate::apps::chat_settings::cert_probe(&host, port).map(|v| v.text().lines().map(str::to_string).collect()))?;
                Ok("Asking the site for its certificate.".into())
            }
            "bad_add" => {
                let site = f(0);
                if site.is_empty() {
                    return Err("Write the site's name.".into());
                }
                let h = bs::add(pb, &site, &f(1))?;
                Ok(format!("{h} is on the list; it and the sites under it will not open."))
            }
            "bad_remove" => {
                let site = f(0);
                if site.is_empty() {
                    return Err("Write the site's name, or all.".into());
                }
                if site.eq_ignore_ascii_case("all") {
                    return Ok(format!("The list is empty ({} removed).", bs::clear(pb)));
                }
                if bs::remove(pb, &site) {
                    Ok(format!("{site} is off the list."))
                } else {
                    Err(format!("{site} is not on the list (a site covered only through a parent site is removed by naming the parent)."))
                }
            }
            "proxy_set" => {
                let kept = proxyset::save(pb.data_root(), &f(0))?;
                Ok(if kept.is_empty() { "The browser connects to sites directly; it applies the next time the browser starts.".into() } else { format!("The browser will use the proxy {kept} from the next time it starts.") })
            }
            "sites_never" | "sites_clear" => {
                let list = parse_sites(&f(0))?;
                let mut pol = Policy::load(pb.data_root(), pb.acting_user());
                if id == "sites_clear" {
                    pol.clear_sites_on_exit = list.clone()
                } else {
                    pol.never_persist = list.clone()
                }
                self.policy_save(&pol)?;
                Ok(if list.is_empty() { "The list is empty.".to_string() } else { format!("{} site(s) in the list.", list.len()) })
            }
            "forget_site" => {
                let host = f(0).to_ascii_lowercase();
                let mut m = crate::apps::browser_media::load(pb);
                if !m.list().iter().any(|(h, _)| *h == host) {
                    return Err(format!("{host} is not in the list."));
                }
                m.revoke(&host);
                crate::apps::browser_media::save(pb, &m);
                Ok(format!("The browser will ask again before {host} uses the camera, the microphone or the screen."))
            }
            other => Err(format!("There is no form {other}.")),
        }
    }

    fn headers(&self) -> Vec<HeaderRule> {
        self.pb().header_store().list().into_iter().map(RealBrowser::rule).collect()
    }

    fn header_save(&self, editing: Option<&str>, rule: &HeaderRule, value: &Secret) -> Result<HeaderRule, String> {
        let store = self.pb().header_store();
        let new = RealBrowser::old_rule(rule);
        let saved = match editing {
            Some(id) => {
                let old = store.list().into_iter().find(|r| r.id == id).ok_or("That rule is gone.")?;
                let new = iyakki_shared::browserheaders::HeaderRule { enabled: old.enabled, ..new };
                store.update(id, new, (!value.is_empty()).then(|| value.expose()))?
            }
            None => store.add(new, value.expose())?,
        };
        self.pb().header_refresh();
        Ok(RealBrowser::rule(saved))
    }

    fn header_enable(&self, id: &str, on: bool) -> Result<HeaderRule, String> {
        let r = self.pb().header_store().set_enabled(id, on)?;
        self.pb().header_refresh();
        Ok(RealBrowser::rule(r))
    }

    fn header_delete(&self, id: &str) -> Result<HeaderRule, String> {
        let r = self.pb().header_store().delete(id)?;
        self.pb().header_refresh();
        Ok(RealBrowser::rule(r))
    }
}

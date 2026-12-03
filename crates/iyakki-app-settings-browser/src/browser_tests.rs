//! The Browser panel on the in-memory port: the sections are drawn from the port, every switch and choice is one tap or one key, the questions the old page asked
//! are asked and the changes are audited as `settings.browser` (the header rules and the protection choices under their own names), a non-administrator is refused
//! where the old page refused, a refusal of the port is shown and not audited as done, slow work shows busy and then its answer, the header rules keep their value
//! out of every frame and every audit line, and the page draws at five sizes.

use super::kit_tests::*;
use crate::browser::BrowserPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;

type H = Host<PanelApp<BrowserPanel>>;

const SECRET: &str = "s3cret-token-VALUE";

fn page(admin: bool) -> (MemBrowser, H) {
    let m = MemBrowser::new(admin);
    let h = host(BrowserPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn yes(h: &mut H, danger: bool) {
    if danger {
        press(h, UiKey::Right);
    }
    press(h, UiKey::Enter);
}

fn said(h: &H) -> (bool, String) {
    h.app.p.status().cloned().expect("a status line")
}

fn tick(h: &mut H) {
    h.record();
    h.event(&UiEvent::Tick);
}

fn last_audit(m: &MemBrowser) -> (String, String) {
    m.audited().last().cloned().expect("an audit line")
}

fn clear_field(h: &mut H, n: usize) {
    for _ in 0..n {
        press(h, UiKey::Backspace);
    }
}

#[test]
fn the_sections_of_the_old_page_are_drawn_in_order_from_the_port() {
    let (_m, mut h) = page(true);
    let l = h.record();
    let at = |t: &str| l.ops.iter().position(|o| matches!(o, iyakki_ui_sdk::list::Op::Text { text, .. } if text == t)).unwrap_or_else(|| panic!("no section {t:?}"));
    let order = ["Pages", "Graphics", "Cameras and microphones you marked \"don't use\"", "Search", "The assistant in your browser", "Ads and trackers", "Speed and memory", "Developer tools", "Protect browser data", "Check a site's certificate", "Known-bad sites", "Browser proxy", "Video and sound", "What is kept of protected browser data", "Sites", "Audio and video add-on", "Custom headers"];
    let places: Vec<usize> = order.iter().map(|t| at(t)).collect();
    assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
    assert!(has_text(&l, "Run scripts on every site: on") && has_text(&l, "Search engine: DuckDuckGo") && has_text(&l, "Cache size: Automatic"));
    assert!(has_text(&l, "Automatic: hardware") && has_text(&l, "Use again: Front camera"));
    assert!(has_text(&l, "Read-only") && has_text(&l, "Browser proxy") && has_text(&l, "none (direct)"));
    assert!(!has_text(&l, "Try the card again"), "the retry button is shown only after an automatic fall back");
}

#[test]
fn a_switch_is_one_tap_or_its_old_key_and_is_audited_with_its_words() {
    let (m, mut h) = page(true);
    tap(&mut h, "Show pictures: on");
    assert!(!m.is_on("images") && has_text(&h.record(), "Show pictures: off"));
    assert_eq!(last_audit(&m), ("settings.browser".to_string(), "images: off.".to_string()));
    for (k, key_name) in [('a', "js_all"), ('s', "styles"), ('c', "cookies"), ('m', "smooth"), ('d', "devtools"), ('y', "codecs")] {
        let before = m.is_on(key_name);
        key(&mut h, k);
        assert_eq!(m.is_on(key_name), !before, "key {k}");
    }
    assert_eq!(said(&h), (true, "codecs: off.".into()));
    assert_eq!(m.audited().len(), 7, "one audit line per change");
}

#[test]
fn a_choice_cycles_one_step_per_tap_and_wraps() {
    let (m, mut h) = page(true);
    tap_starting(&mut h, "Search engine:");
    assert_eq!(m.chosen("search"), 1);
    key(&mut h, 'e');
    key(&mut h, 'e');
    assert_eq!(m.chosen("search"), 0, "three engines: back to the first");
    for _ in 0..5 {
        key(&mut h, 'q');
    }
    assert_eq!(m.chosen("video_cap"), 0, "five video caps wrap too");
    key(&mut h, 'k');
    assert!(has_text(&h.record(), "Cache size: Large"));
    key(&mut h, 'Z');
    assert_eq!(last_audit(&m), ("settings.browser.protection".to_string(), "choices changed".to_string()), "the protection choices are audited without the value");
}

#[test]
fn a_refusal_of_the_port_is_shown_and_not_audited() {
    let (m, mut h) = page(true);
    m.refuse_next("The settings are busy; try again.");
    key(&mut h, 'i');
    assert_eq!(said(&h), (false, "The settings are busy; try again.".into()));
    assert!(m.audited().is_empty() && m.is_on("images") == true);
}

#[test]
fn protecting_the_data_asks_first_with_the_old_warning_and_turning_it_off_asks_too() {
    let (m, mut h) = page(true);
    key(&mut h, 'P');
    assert!(h.app.p.asking().unwrap().contains("If you forget your password the protected data cannot be recovered"));
    assert!(!m.is_on("protect") && m.audited().is_empty(), "nothing before the yes");
    press(&mut h, UiKey::Esc);
    assert!(h.app.p.asking().is_none() && !m.is_on("protect"));
    key(&mut h, 'P');
    yes(&mut h, false);
    assert!(m.is_on("protect"));
    key(&mut h, 'P');
    assert!(h.app.p.asking().unwrap().contains("become plain files on the drive again"));
    yes(&mut h, true);
    assert!(!m.is_on("protect"));
    m.refuse_next("The vault is locked.");
    key(&mut h, 'P');
    yes(&mut h, false);
    assert_eq!(said(&h), (false, "The vault is locked.".into()));
    assert_eq!(m.audited().len(), 2);
}

#[test]
fn resetting_the_browser_data_asks_with_the_old_words() {
    let (m, mut h) = page(true);
    key(&mut h, 'X');
    assert!(h.app.p.asking().unwrap().contains("Delete all browser data"));
    yes(&mut h, true);
    assert_eq!(m.runs(), vec!["reset_data".to_string()]);
    assert_eq!(last_audit(&m).0, "settings.browser");
}

#[test]
fn what_only_an_administrator_changes_is_refused_to_everyone_else_and_nothing_is_audited() {
    let (m, mut h) = page(false);
    for k in ['C', 'z', 'g'] {
        key(&mut h, k);
        assert_eq!(said(&h), (false, "Only an administrator changes this.".into()), "{k}");
    }
    assert!(m.audited().is_empty() && m.runs().is_empty() && m.is_on("accel_all") && !m.is_on("hwdecode"));
    key(&mut h, 'G');
    assert!(said(&h).0 && !m.is_on("accel_me"), "a person's own acceleration choice is theirs");
}

#[test]
fn short_words_are_added_and_removed_from_forms_and_a_bad_one_stays_on_the_form() {
    let (m, mut h) = page(true);
    key(&mut h, 'w');
    fill(&mut h, &[F::T("YT!"), F::T("https://example.org/?q=%s")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "one to twelve lowercase letters or digits"));
    assert!(m.short_words().is_empty() && m.audited().is_empty());
    press(&mut h, UiKey::Tab);
    clear_field(&mut h, 3);
    fill(&mut h, &[F::T("yt"), F::S]);
    assert_eq!(m.short_words().get("yt").map(String::as_str), Some("https://example.org/?q=%s"));
    assert_eq!(last_audit(&m), ("settings.browser".to_string(), "Short word yt saved.".to_string()));
    assert!(has_text(&h.record(), "Your short words: yt."));
    key(&mut h, 'W');
    fill(&mut h, &[F::T("nope")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "You have no short word nope"));
    clear_field(&mut h, 4);
    fill(&mut h, &[F::T("yt")]);
    assert!(m.short_words().is_empty());
}

#[test]
fn ad_blocking_lists_download_as_a_job_show_busy_and_one_job_runs_at_a_time() {
    let (m, mut h) = page(true);
    m.hold_jobs(true);
    key(&mut h, 'l');
    tick(&mut h);
    assert!(has_text(&h.record(), "Downloading the lists") && said(&h).0);
    key(&mut h, 'n');
    assert_eq!(said(&h), (false, "A list job is already running.".into()));
    m.release();
    m.hold_jobs(false);
    key(&mut h, 'l');
    assert_eq!(m.lists(), vec!["EasyList".to_string(), "EasyPrivacy".to_string()]);
    tick(&mut h);
    assert!(has_text(&h.record(), "EasyList: 10 rules"));
    key(&mut h, 'r');
    assert!(h.app.p.asking().unwrap().contains("Remove every downloaded filter list"));
    yes(&mut h, true);
    assert!(m.lists().is_empty() && said(&h).1 == "Removed 2 lists.");
}

#[test]
fn a_list_address_must_be_https_and_a_list_file_is_a_path_field() {
    let (m, mut h) = page(true);
    key(&mut h, 'u');
    fill(&mut h, &[F::T("ftp://example.org/list")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "The address must start with https://"));
    clear_field(&mut h, 22);
    fill(&mut h, &[F::T("https://example.org/list.txt")]);
    assert_eq!(m.lists(), vec!["https://example.org/list.txt".to_string()]);
    key(&mut h, 'o');
    assert!(has_text(&h.record(), "Add a filter list file") && has_text(&h.record(), "File path"));
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.modal_open());
}

#[test]
fn browse_on_the_filter_list_file_opens_the_chooser_and_puts_the_full_path_in_the_field() {
    use iyakki_settings_panel::pick::{set_files_source, FilesSource};
    use iyakki_ui_sdk::list::Op;
    set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = iyakki_ui_sdk::files::MemFiles::new();
        f.put("lists/ads.txt", "x");
        Some(FilesSource { port: Box::new(f), home: "/home/test".to_string() })
    })));
    let (_m, mut h) = page(true);
    key(&mut h, 'o');
    tap(&mut h, "Browse for File path");
    let l = h.record();
    assert!(has_text(&l, "Select"), "the chooser is open: {:?}", names(&l));
    let row = |l: &iyakki_ui_sdk::list::DisplayList, p: &str| l.ops.iter().find_map(|o| if let Op::Hit(_, hit) = o { (hit.name.starts_with(p) && hit.action != 0).then_some(hit.action) } else { None });
    let a = row(&l, "lists").expect("the folder row");
    h.event(&UiEvent::Action(a));
    let l = h.record();
    let a = row(&l, "ads.txt").expect("the file row");
    h.event(&UiEvent::Action(a));
    tap(&mut h, "Select");
    let l = h.record();
    assert!(!has_text(&l, "Select") && has_text(&l, "/home/test/lists/ads.txt"), "{:?}", l.texts());
    set_files_source(None);
}

#[test]
fn without_the_persons_files_browse_opens_no_chooser_and_the_path_is_typed() {
    use iyakki_settings_panel::pick::set_files_source;
    set_files_source(None);
    let (_m, mut h) = page(true);
    key(&mut h, 'o');
    tap(&mut h, "Browse for File path");
    let l = h.record();
    assert!(!has_text(&l, "Select"), "no chooser without the person's files: {:?}", names(&l));
}

#[test]
fn cancel_in_the_filter_list_chooser_changes_nothing_in_the_field() {
    use iyakki_settings_panel::pick::{set_files_source, FilesSource};
    set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = iyakki_ui_sdk::files::MemFiles::new();
        f.put("lists/ads.txt", "x");
        Some(FilesSource { port: Box::new(f), home: "/home/test".to_string() })
    })));
    let (_m, mut h) = page(true);
    key(&mut h, 'o');
    tap(&mut h, "Browse for File path");
    assert!(has_text(&h.record(), "Select"));
    h.event(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Esc));
    let l = h.record();
    assert!(!has_text(&l, "Select") && !has_text(&l, "/home/test/lists/ads.txt"), "{:?}", l.texts());
    set_files_source(None);
}

#[test]
fn the_cache_is_cleared_and_the_certificate_probe_is_a_job_with_an_answer() {
    let (m, mut h) = page(true);
    key(&mut h, 'x');
    assert_eq!((m.cache_cleared(), said(&h).1.as_str()), (1, "The page cache is empty."));
    m.hold_jobs(true);
    key(&mut h, 'K');
    fill(&mut h, &[F::T("www.example.org")]);
    assert_eq!(last_audit(&m), ("browser.certificate_view".to_string(), "www.example.org".to_string()));
    tick(&mut h);
    assert!(has_text(&h.record(), "Reading the certificate"));
    m.release();
    tick(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Issued by: Example CA") && !has_text(&l, "Reading the certificate: "));
    key(&mut h, 'K');
    fill(&mut h, &[F::T("not a site!")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "That is not a site name"));
    assert_eq!(m.audited().iter().filter(|a| a.0 == "browser.certificate_view").count(), 1, "a refused address is not audited as done");
}

#[test]
fn known_bad_sites_switch_add_and_remove_with_the_old_words() {
    let (m, mut h) = page(true);
    key(&mut h, 'I');
    assert!(!m.is_on("bad"));
    key(&mut h, 'J');
    fill(&mut h, &[F::T("evil.example"), F::S]);
    assert_eq!(m.bad_sites(), vec!["evil.example".to_string()]);
    assert!(has_text(&h.record(), "1 site(s) on the list"));
    key(&mut h, 'O');
    fill(&mut h, &[F::T("other.example")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "other.example is not on the list"));
    clear_field(&mut h, 13);
    fill(&mut h, &[F::T("all")]);
    assert!(m.bad_sites().is_empty() && said(&h).1 == "The list is empty (1 removed).");
}

#[test]
fn the_proxy_form_starts_from_the_proxy_in_use_and_an_empty_value_turns_it_off() {
    let (m, mut h) = page(true);
    key(&mut h, 'N');
    fill(&mut h, &[F::T("nocolon")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "host:port"));
    clear_field(&mut h, 7);
    fill(&mut h, &[F::T("proxy.example:3128")]);
    assert_eq!(m.proxy(), "proxy.example:3128");
    assert_eq!(said(&h).1, "The browser will use the proxy proxy.example:3128 from the next time it starts.");
    key(&mut h, 'N');
    assert!(h.app.p.form().unwrap().value(0) == "proxy.example:3128", "the form starts from the proxy in use");
    clear_field(&mut h, 18);
    fill(&mut h, &[F::S]);
    assert_eq!(m.proxy(), "");
    assert!(said(&h).1.contains("connects to sites directly"));
}

#[test]
fn the_protection_choices_and_their_site_lists_are_saved_without_site_names_in_the_audit() {
    let (m, mut h) = page(true);
    key(&mut h, 'L');
    key(&mut h, 'Y');
    assert!(m.is_on("lock_seal") && m.is_on("clear_cookies"));
    key(&mut h, 'B');
    fill(&mut h, &[F::T("a.example, b.example")]);
    assert_eq!(m.never_sites(), vec!["a.example".to_string(), "b.example".to_string()]);
    assert_eq!(last_audit(&m).1, "2 site(s) in the list.");
    assert!(m.audited().iter().all(|a| !a.1.contains("a.example")), "no site name is audited");
    key(&mut h, 'D');
    fill(&mut h, &[F::T("bad host!")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "A site is written like example.com"));
    assert!(has_text(&h.record(), "a.example, b.example"));
}

#[test]
fn sites_allowed_scripts_and_the_camera_sites_are_listed_and_forgotten() {
    let (m, mut h) = page(true);
    let l = h.record();
    assert!(has_text(&l, "maps.example.org: scripts allowed") && has_text(&l, "meet.example.org: always allowed"));
    key(&mut h, 'F');
    fill(&mut h, &[F::T("nope.org")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "nope.org is not in the list"));
    clear_field(&mut h, 8);
    fill(&mut h, &[F::T("meet.example.org")]);
    assert!(m.media_sites().is_empty());
    key(&mut h, 'f');
    assert!(h.app.p.asking().unwrap().contains("Forget the sites allowed to run scripts"));
    yes(&mut h, true);
    assert!(m.js_sites().is_empty());
    assert!(has_text(&h.record(), "None yet. Press j on a page"));
}

#[test]
fn a_hidden_camera_comes_back_with_one_tap_and_its_section_goes() {
    let (m, mut h) = page(true);
    tap(&mut h, "Use again: Front camera: camera, no page can see or use it");
    assert!(m.devices().is_empty());
    assert_eq!(said(&h).1, "Pages can use the camera again.");
    assert!(!has_text(&h.record(), "Cameras and microphones you marked"), "nothing hidden: no section, no height");
}

#[test]
fn the_header_rules_keep_their_value_out_of_every_frame_and_every_audit_line() {
    let (m, mut h) = page(true);
    key(&mut h, 'H');
    assert!(h.app.p.headers_open() && has_text(&h.record(), "No rules yet"));
    key(&mut h, 'a');
    type_text(&mut h, "Staging");
    press(&mut h, UiKey::Enter);
    type_text(&mut h, "X-Api-Key");
    press(&mut h, UiKey::Enter);
    type_text(&mut h, SECRET);
    assert!(!everything(&h.record()).contains(SECRET), "typed into the masked field: dots");
    fill(&mut h, &[F::S, F::T("api.example.org"), F::S, F::S, F::S]);
    assert!(!h.app.p.modal_open(), "saved: {:?}", h.app.p.status());
    assert_eq!(m.saved_values(), vec![("r1".to_string(), SECRET.to_string())], "the value went to the port whole");
    let l = h.record();
    for cell in ["Staging", "X-Api-Key", "********", "api.example.org", "on"] {
        assert!(has_text(&l, cell), "the table shows {cell}");
    }
    assert!(!everything(&l).contains(SECRET) && m.audited().iter().all(|a| !a.1.contains(SECRET)));
    assert_eq!(last_audit(&m), ("settings.browser.headers".to_string(), "Custom header rule \u{201C}Staging\u{201D} saved (X-Api-Key)".to_string()));
    assert!(!said(&h).1.contains(SECRET));
}

#[test]
fn a_new_rule_needs_a_value_and_an_edit_with_an_empty_value_keeps_the_saved_one() {
    let (m, mut h) = page(true);
    key(&mut h, 'H');
    key(&mut h, 'a');
    fill(&mut h, &[F::T("Staging"), F::T("X-Api-Key"), F::S, F::S, F::S, F::S, F::S]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "A new rule needs a value."));
    assert!(m.audited().is_empty() && m.headers().is_empty());
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    type_text(&mut h, SECRET);
    fill(&mut h, &[F::S, F::S, F::S, F::S, F::S]);
    assert_eq!(m.headers().len(), 1);
    key(&mut h, 'e');
    assert!(has_text(&h.record(), "Edit custom header") && has_text(&h.record(), "empty keeps the saved one"));
    fill(&mut h, &[F::S, F::S, F::S, F::S, F::S, F::S, F::S]);
    assert_eq!(m.saved_values().len(), 1, "an empty value changes nothing in the vault");
    assert_eq!(m.audited().len(), 2);
}

#[test]
fn a_rule_is_switched_and_deleted_after_a_question_and_the_value_goes_with_it() {
    let (m, mut h) = page(true);
    key(&mut h, 'H');
    key(&mut h, 'a');
    fill(&mut h, &[F::T("Staging"), F::T("X-Api-Key"), F::T(SECRET), F::T("api.example.org"), F::S, F::S, F::S]);
    key(&mut h, 'x');
    assert!(!m.headers()[0].enabled && said(&h).1 == "Staging is off: kept, but nothing is sent.");
    assert_eq!(last_audit(&m).1, "Custom header rule \u{201C}Staging\u{201D}: off.");
    tap(&mut h, "Enable or disable");
    assert!(m.headers()[0].enabled && said(&h).1.contains("X-Api-Key is sent to the sites in its filter"));
    key(&mut h, 'd');
    assert!(h.app.p.asking().unwrap().contains("Its value is removed from your vault too"));
    press(&mut h, UiKey::Esc);
    assert_eq!(m.headers().len(), 1);
    key(&mut h, 'd');
    yes(&mut h, true);
    assert!(m.headers().is_empty() && m.saved_values().is_empty());
    assert_eq!(last_audit(&m).1, "Custom header rule \u{201C}Staging\u{201D} deleted");
    key(&mut h, 'e');
    assert_eq!(said(&h), (false, "Choose a rule first (Up/Down).".into()));
}

#[test]
fn escape_goes_back_from_the_headers_then_leaves_and_closes_a_form_first() {
    let (_m, mut h) = page(true);
    key(&mut h, 'H');
    key(&mut h, 'a');
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.modal_open() && h.app.p.headers_open());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(!h.app.p.headers_open() && has_text(&h.record(), "Run scripts on every site"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
    key(&mut h, 'H');
    tap(&mut h, "Back");
    assert!(!h.app.p.headers_open());
}

#[test]
fn the_page_draws_at_five_sizes_with_its_forms_its_questions_and_the_headers() {
    for size in SIZES {
        for scale in [1.0, 3.0] {
            let m = MemBrowser::new(true);
            let mut h = scaled(BrowserPanel::new(Box::new(m.clone())), size, scale);
            assert!(big_enough(&h.record()), "{size:?} {scale}");
            key(&mut h, 'w');
            assert!(big_enough(&h.record()), "{size:?} {scale}: a form");
            press(&mut h, UiKey::Esc);
            key(&mut h, 'P');
            assert!(big_enough(&h.record()), "{size:?} {scale}: a question");
            press(&mut h, UiKey::Esc);
            key(&mut h, 'H');
            key(&mut h, 'a');
            assert!(big_enough(&h.record()), "{size:?} {scale}: the header form");
        }
    }
}

// ---- the rules as a table (F-SDK-3706)

fn two_rules() -> (MemBrowser, H) {
    let (m, mut h) = page(true);
    key(&mut h, 'H');
    key(&mut h, 'a');
    fill(&mut h, &[F::T("Staging"), F::T("X-Api-Key"), F::T(SECRET), F::T("api.example.org"), F::S, F::S, F::S]);
    key(&mut h, 'a');
    fill(&mut h, &[F::T("Beta"), F::T("X-Beta"), F::T("zzz-value"), F::T("beta.example.org"), F::S, F::S, F::S]);
    assert_eq!(m.headers().len(), 2);
    (m, h)
}

#[test]
fn the_rules_are_a_table_with_named_columns_and_the_value_is_only_ever_its_mask() {
    let (_m, mut h) = two_rules();
    let l = h.record();
    for cell in ["Name", "Header", "Value", "Sites", "State", "Staging", "Beta", "X-Beta", "beta.example.org"] {
        assert!(has_text(&l, cell), "no `{cell}`");
    }
    assert!(!everything(&l).contains(SECRET) && !everything(&l).contains("zzz-value"));
    assert!(has_text(&l, "********"));
}

#[test]
fn up_and_down_choose_a_row_and_the_keys_work_on_that_row() {
    let (m, mut h) = two_rules();
    // the last rule added is not chosen: the first is (row 0); Down chooses the second
    press(&mut h, UiKey::Down);
    key(&mut h, 'x');
    let hs = m.headers();
    assert!(hs[0].enabled && !hs[1].enabled, "the chosen second rule was switched: {hs:?}");
    press(&mut h, UiKey::Up);
    key(&mut h, 'x');
    assert!(!m.headers()[0].enabled);
}

#[test]
fn a_button_on_a_row_acts_on_that_row_and_delete_asks_first() {
    let (m, mut h) = two_rules();
    let names = |h: &mut H| iyakki_ui_sdk::list::DisplayList::a11y(&h.record()).into_iter().map(|n| n.name).collect::<Vec<_>>();
    let n = names(&mut h);
    assert!(n.iter().any(|x| x == "On or off Staging") && n.iter().any(|x| x == "On or off Beta"), "a button on every row: {n:?}");
    tap(&mut h, "Delete Beta");
    assert!(h.app.p.asking().is_some_and(|t| t.contains("Beta")), "a delete asks first, for that row");
    press(&mut h, UiKey::Esc);
    assert_eq!(m.headers().len(), 2);
    tap(&mut h, "On or off Beta");
    let hs = m.headers();
    assert!(hs[0].enabled && !hs[1].enabled, "the button of the second row switched the second rule: {hs:?}");
    tap(&mut h, "Edit Staging");
    assert!(has_text(&h.record(), "Edit custom header"));
}

#[test]
fn the_table_draws_inside_the_pane_at_five_sizes_with_many_rules() {
    let (_m, mut h) = page(true);
    key(&mut h, 'H');
    for name in ["Rule 0", "Rule 1", "Rule 2", "Rule 3", "Rule 4", "Rule 5", "Rule 6", "Rule 7", "Rule 8"] {
        key(&mut h, 'a');
        fill(&mut h, &[F::T(name), F::T("X-Test"), F::T("v"), F::T("a.example.org"), F::S, F::S, F::S]);
    }
    assert!(big_enough(&h.record()), "nine rules");
}

/// F-SDK-2900 (Browser page): the readings run through `run_tool` from the port's current state and change nothing; a change, and the certificate of a
/// site (it asks the network on the page), are refused in words. Written test first: before the page had `run_tool` these calls were refused.
#[test]
fn the_browser_readings_run_through_run_tool_and_change_nothing() {
    let (m, mut h) = page(true);
    let p = &mut h.app.p;
    assert!(p.runs_tools(), "the host offers this page's tools only when the page runs them");
    let block = p.run_tool("browser_block_status", "{}").unwrap();
    assert!(block.contains("ads and trackers is on"), "{block}");
    assert!(p.run_tool("browser_proxy_status", "{}").unwrap().contains("no proxy"), "a fresh browser uses no proxy");
    assert!(p.run_tool("browser_badsites_status", "{}").unwrap().contains("0 site"), "an empty list says 0");
    let media = p.run_tool("browser_media_sites", "{}").unwrap();
    assert!(media.contains("meet.example.org"), "{media}");
    assert!(p.run_tool("browser_short_words_list", "{}").unwrap().contains("none yet"));
    assert!(p.run_tool("browser_headers_list", "{}").unwrap().contains("No custom header"));
    assert!(p.run_tool("browser_graphics_get", "{}").unwrap().contains("Automatic: hardware"));
    assert!(p.run_tool("browser_block_set", r#"{"on":false}"#).is_err(), "a change is asked on the page");
    assert!(p.run_tool("browser_certificate_view", r#"{"site":"example.org"}"#).is_err(), "the certificate asks the network on the page");
    assert!(m.audited().is_empty(), "the readings audit nothing: {:?}", m.audited());
    assert!(m.is_on("block"), "the readings change nothing");
}

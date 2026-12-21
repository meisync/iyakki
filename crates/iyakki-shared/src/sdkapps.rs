//! Which SDK version of an app the person chose (F-SDK-34): EDIT and CLI each have an old screen and a version written on the UI SDK
//! (`iyakki-app-edit`, `iyakki-app-terminal`). The old screens stay; this is the person's own choice between them, kept as one line of
//! words in the core's app data (`app` [`APP`], key [`KEY`], for the person), so the shell, the Settings page and the chat tool read
//! and write the same text. Nothing is chosen until the person says so, except the apps that [`default_on`] says (every app of [`IDS`] but the few of [`OPT_IN`], owner 2026-12-16): the old screen stays reachable by the word `classic-<id>`, per app or by the master row.

/// The app data namespace and key the choice is kept under.
pub const APP: &str = "shell";
pub const KEY: &str = "sdk-apps";

/// The apps that have an SDK version, as the app ids the shell and the policy know.
/// `widgets` is the component test bench (crate `iyakki-app-widgets`): it opens in place of SAMPLE.
/// `linuxwin` is LINUX WINDOW on the SDK (crate `iyakki-app-linuxwin`).
pub const IDS: [&str; 27] = ["edit", "cli", "calendar", "runs", "chat", "settings", "widgets", "doctor", "cameras", "linuxwin", "remote", "scan", "devtools", "checkup", "system", "disks", "pdf", "mesh", "rag", "inbox", "tales", "k8s", "lab", "store", "flows", "git", "dash"];

/// The key (same app data) of the person's choice to show the BOARD app written on the UI SDK as the AI IDE's Board tab, `on` or absent (F-SDK-3100). It is chosen
/// with the same tools as the apps, under the name [`IDE_BOARD`]; it is not an app of its own, so it is not in [`IDS`].
pub const IDE_BOARD_KEY: &str = "ide-board-sdk";
/// The name the chat tool takes for that choice.
pub const IDE_BOARD: &str = "ide-board";

/// The Settings switch of the AI IDE's Board tab (KI-9545): key `sdk_ide-board`, label and line. It sits after the per-app rows; the choice is kept under
/// [`IDE_BOARD_KEY`] by the core, the same text the chat tool writes.
pub fn ide_board_row() -> (String, String, String) {
    (format!("sdk_{IDE_BOARD}"), label_of("Board tab"), "The AI IDE's Board tab (the graph of the workspace: pan, zoom and fit) with the new screens; the usual one stays. It applies the next time a workspace is opened in the AI IDE.".to_string())
}

/// The sentence for the AI IDE's Board tab, for the person.
pub fn describe_ide_board(kept: Option<&str>) -> String {
    format!("The AI IDE's Board tab ({IDE_BOARD}): {}.", if kept == Some("on") { "the SDK version" } else { "the usual screen" })
}

/// F-SDK-2701: the key (same app data) of the person's choice to open HOST FILES written on the UI SDK where the older dialog opened (a save-out of bytes from DATA, the options of a
/// shared folder), `on`, `off` or absent. The SDK app is the default since 2026-12-08 (owner: retire the old where the SDK app replaces it); `off` keeps the usual dialog for those who chose it. It is chosen with the same tools as the apps, under the name
/// [`HOSTFILES`]; it is not an app of its own, so it is not in [`IDS`].
pub const HOSTFILES_KEY: &str = "hostfiles-sdk";
/// The name the chat tool takes for that choice.
pub const HOSTFILES: &str = "hostfiles";

/// Whether the kept text says the entries open the SDK app. Q-RETIRE-1208 (owner 2026-12-08): the SDK app is the default; only a stored `off` (the person's own earlier
/// choice, kept) brings the usual dialog back. An absent or any other word is the SDK app.
pub fn hostfiles_is_sdk(kept: Option<&str>) -> bool {
    kept != Some("off")
}

/// The sentence for the host-files entries, for the person.
pub fn describe_hostfiles(kept: Option<&str>) -> String {
    format!("The host files entries (save to the computer, the options of a shared folder; {HOSTFILES}): {}.", if hostfiles_is_sdk(kept) { "the SDK app" } else { "the usual dialog" })
}

/// The words of each app in [`IDS`], in the same order: (id, the name in capitals the Settings row shows, one line of what the SDK version is). ONE table
/// in ONE place: the Appearance page and the chat tool are built from it, so an app added to [`IDS`] cannot be left without a switch (the length of the
/// array is the length of [`IDS`], and the test `every_id_has_its_words_in_the_same_order` fails when the two differ).
pub const INFO: [(&str, &str, &str); 27] = [
    ("edit", "EDIT", "The editor with the new screens: pinch changes the text size; the usual one stays."),
    ("cli", "CLI", "The command line with the new screens and the whole-session terminal; the usual one stays."),
    ("calendar", "CALENDAR", "The calendar with the new screens; the usual one stays."),
    ("runs", "RUNS", "The small runs screen with the new screens (not the full timeline); the full RUNS screen stays the usual one."),
    ("chat", "CHAT", "The small chat with the new screens (not the full chat screen); the usual one stays."),
    ("settings", "SETTINGS", "Settings with the new screens; areas without a panel open the usual Settings; the usual one stays."),
    ("widgets", "WIDGETS test bench", "The component test bench with the new screens: try every widget by hand and report issues; it opens in place of SAMPLE."),
    ("doctor", "DOCTOR", "What is wrong with this computer, each with one safe fix button, with the new screens; the usual one stays."),
    ("cameras", "CAMERAS", "The live camera grid, snapshots and moving a camera, with the new screens; the usual one stays."),
    ("linuxwin", "LINUX WINDOW", "The graphical Linux program in a window, with the new screens; the usual one stays."),
    ("remote", "REMOTE files", "SFTP and FTPS servers, browse, upload and download, with the new screens; the usual one stays."),
    ("scan", "SCAN", "The network scan with the new screens; the usual one stays."),
    ("devtools", "DEVTOOLS", "The developer tools (JSON, Base64, hashes, regex, diff and more) with the new screens; the usual one stays."),
    ("checkup", "CHECKUP", "The guided hardware self-test with the new screens; the usual one stays."),
    ("system", "SYSTEM", "The system overview with the new screens; the usual one stays."),
    ("disks", "DISKS", "Drives: mount, unmount and eject, with the new screens; the usual one stays."),
    ("pdf", "PDF", "The PDF viewer with the new screens; the usual one stays."),
    ("mesh", "MESH", "The paired computers with the new screens; the usual one stays."),
    ("rag", "RAG", "Search in your own documents with the new screens; the usual one stays."),
    ("inbox", "INBOX", "The inbox with the new screens; the usual one stays."),
    ("tales", "TALES", "Stories, the consent card and the sound check, with the new screens; the usual one has the pictures and stays."),
    ("k8s", "K8S", "The cluster screen with the new screens; the usual one stays."),
    ("lab", "LAB", "The model lab with the new screens; the usual one stays."),
    ("store", "STORE", "The store with the new screens, with the Setup page; the usual one stays for those who go back."),
    ("flows", "FLOWS", "Flows with the new screens; the usual editor, graph and board stay."),
    ("git", "GIT", "The Git repositories browser with the new screens; the usual one stays."),
    ("dash", "DASH", "The dashboard with the new screens; the usual one stays."),
];

/// The name of each app in plain words, in the same order as [`IDS`] (what the Appearance row says before "(new screens, experimental)").
pub const WORDS: [&str; 27] = [
    "Editor", "Terminal", "Calendar", "Runs", "Chat", "Settings", "Widget test bench", "Doctor", "Cameras", "Linux window", "Remote files", "Network scan", "Developer tools",
    "Hardware check-up", "System", "Drives", "PDF viewer", "Paired computers", "Document search", "Inbox", "Tales", "Cluster", "Model lab", "Store", "Flows", "Git repositories", "Dashboard",
];

/// The label of an app's switch: its name in words and what kind of screen it is (no "UI SDK", no "version").
pub fn label_of(word: &str) -> String {
    format!("{word} (new screens, experimental)")
}

/// The Settings switch of an app: its key (`sdk_<id>`), its label (`<Name> (new screens, experimental)`) and its line; `None` for an id that has no version.
pub fn row(id: &str) -> Option<(String, String, String)> {
    INFO.iter().position(|i| i.0 == id).map(|n| (format!("sdk_{id}"), label_of(WORDS[n]), INFO[n].2.to_string()))
}

/// Every id of [`IDS`] with its switch, in order (what the Appearance page shows).
pub fn rows() -> Vec<(String, String, String)> {
    IDS.iter().filter_map(|id| row(id)).collect()
}

/// The ids as one sentence (`edit, cli and dash`), the same text the refusal of an unknown id uses.
pub fn ids_text() -> &'static str {
    static T: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let (last, rest) = IDS.split_last().map_or(("", &IDS[..0]), |(l, r)| (*l, r));
        format!("{} and {}", rest.join(", "), last)
    })
}

/// The description of the chat tool that says which apps have a version (built from [`INFO`], so it lists every id).
pub fn read_tool_description() -> &'static str {
    static T: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    T.get_or_init(|| format!("Say which of {} opens with the new screens (experimental) and which with the usual screen.", IDS.iter().map(|i| i.to_uppercase()).collect::<Vec<_>>().join(", ")))
}

/// The description of the chat tool that switches one app (built from [`INFO`]).
pub fn set_tool_description() -> &'static str {
    static T: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let names = INFO.iter().map(|i| i.1).collect::<Vec<_>>().join(", ");
        format!("Choose, for any of {names} (ids: {}), the new screens (experimental) or the usual screen. It applies the next time the app is opened. The person approves a card first.", ids_text())
    })
}

/// The words the Settings search matches the Appearance page on, so a person typing an app name finds the switch.
pub fn search_words() -> String {
    format!("experimental sdk version {}", IDS.join(" "))
}

/// The apps of [`IDS`] whose SDK version is NOT the default yet, each with the reason (owner request 2026-12-16: every app that has an SDK version opens it by
/// default; these stay the person's choice until the reason is gone). The reasons are the open entries of KNOWN-ISSUES.md (KI-4040, KI-1360, KI-4080, KI-1400,
/// KI-9490, F-SDK-945, F-SDK-330). To bring one into the default: delete its line here (the opt-out word `classic-<id>` then applies to it).
pub const OPT_IN: [(&str, &str); 7] = [
    ("cli", "The SDK terminal has no Terminal, CLIs and Connections tabs yet (KI-4040), which the usual command line has."),
    ("runs", "The small runs screen is not the full timeline; the full RUNS screen is already the SDK one and has no switch (F-SDK-330)."),
    ("widgets", "A component test bench for developers that opens in place of SAMPLE, not an app a person opens on purpose."),
    ("cameras", "No add, edit or remove of a saved camera, no recordings and no motion pages yet (F-SDK-945), which the usual screen has."),
    ("linuxwin", "A graphical program in a window needs the Linux-window base installed, and the screen still shows the install prompt after it succeeded (KI-9490)."),
    ("tales", "No pictures, no chat that revises a story and no saved sound yet (KI-1400), which the usual screen has."),
    ("lab", "Pictures are limited to 512 pixels, no compare, no VIDEO tab and no file browser (KI-1360, KI-4080), which the usual screen has."),
];

/// Whether the SDK version of `id` is the default: an app of [`IDS`] that is not in [`OPT_IN`] (F-SDK-7503 began it with SETTINGS, the owner's request of 2026-12-16 made it
/// every app that has a version). The person has it until they say otherwise, by the word `classic-<id>` in the kept text.
pub fn default_on(id: &str) -> bool {
    IDS.contains(&id) && !OPT_IN.iter().any(|o| o.0 == id)
}

/// The apps that are the SDK version by default, in the order of [`IDS`].
pub fn default_ids() -> Vec<&'static str> {
    IDS.iter().copied().filter(|id| default_on(id)).collect()
}

/// The word kept when the person went back to the usual screen of an app that is on by default.
pub fn opt_out_word(id: &str) -> String {
    format!("classic-{id}")
}

/// Whether `w` is the opt-out word of an app that is on by default.
fn is_opt_out(w: &str) -> bool {
    default_ids().iter().any(|d| w == opt_out_word(d))
}

/// The ids named in the kept text (only known ids, each once, in the order of [`IDS`]), plus the apps that are on by default and not opted out of.
pub fn chosen(text: Option<&str>) -> Vec<&'static str> {
    let words: Vec<&str> = text.unwrap_or("").split_whitespace().collect();
    IDS.iter().copied().filter(|id| words.contains(id) || (default_on(id) && !words.contains(&opt_out_word(id).as_str()))).collect()
}

/// Whether `id` is chosen in the kept text.
pub fn is_chosen(text: Option<&str>, id: &str) -> bool {
    chosen(text).contains(&id)
}

/// The text to keep after `id` is switched `on` or off; an unknown id is refused.
pub fn with(text: Option<&str>, id: &str, on: bool) -> Result<String, String> {
    if !IDS.contains(&id) {
        return Err(format!("only {} have the new screens", ids_text()));
    }
    // the words the person wrote: app ids (only their own explicit choices) and opt-out words; an app on by default is written only when it is opted out of
    let words: Vec<&str> = text.unwrap_or("").split_whitespace().collect();
    let mut now: Vec<&str> = IDS.iter().copied().filter(|i| words.contains(i) && *i != id).collect();
    let mut outs: Vec<String> = default_ids().iter().filter(|d| **d != id && words.contains(&opt_out_word(d).as_str())).map(|d| opt_out_word(d)).collect();
    if on {
        now.push(IDS.iter().copied().find(|i| *i == id).unwrap_or(IDS[0]));
    } else if default_on(id) {
        outs.push(opt_out_word(id));
    }
    now.sort_by_key(|i| IDS.iter().position(|x| x == i));
    let mut all: Vec<String> = now.iter().map(|w| w.to_string()).collect();
    all.extend(outs);
    Ok(all.join(" "))
}

/// One sentence for the person: what is chosen.
pub fn describe(text: Option<&str>) -> String {
    let c = chosen(text);
    let one = |id: &str| format!("{}: {}", id.to_uppercase(), if c.contains(&id) { "the SDK version" } else { "the usual screen" });
    format!("{}.", IDS.iter().map(|id| one(id)).collect::<Vec<_>>().join(". "))
}

/// The master switch on the Appearance page: its key, its label and its line (the same shape as [`row`]).
pub const MASTER: (&str, &str, &str) = ("sdk_all", "Use the new screens everywhere (experimental)", "Every app that has the new screens opens them at once; each app can still be switched back on its own row.");

/// The text after the master switch turns every app on: every id of [`IDS`], in order (words that are not app ids are kept as they were).
pub fn set_all(text: Option<&str>) -> String {
    let mut words: Vec<&str> = text.unwrap_or("").split_whitespace().filter(|w| !IDS.contains(w) && !is_opt_out(w)).collect();
    words.extend(IDS.iter().copied());
    words.join(" ")
}

/// The text after the master switch turns every app off: no id of [`IDS`] (words that are not app ids are kept as they were).
pub fn clear_all(text: Option<&str>) -> String {
    let mut words: Vec<String> = text.unwrap_or("").split_whitespace().filter(|w| !IDS.contains(w) && !is_opt_out(w)).map(str::to_string).collect();
    words.extend(default_ids().iter().map(|d| opt_out_word(d)));
    words.join(" ")
}

/// Whether the master reads on: every id of [`IDS`] is chosen (a per-app switch off makes it read off).
pub fn all_chosen(text: Option<&str>) -> bool {
    IDS.iter().all(|id| is_chosen(text, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The apps whose SDK version stays the person's choice (the owner's request of 2026-12-16 made every other app of [`IDS`] the default); the test names them
    /// as plain words, so a change of the list is a deliberate edit in two places.
    const STAY_OPT_IN: [&str; 7] = ["cli", "runs", "widgets", "cameras", "linuxwin", "tales", "lab"];

    #[test]
    fn every_app_that_has_an_sdk_version_opens_it_by_default_except_the_listed_ones_and_each_can_go_back() {
        for id in IDS {
            let expected = !STAY_OPT_IN.contains(&id);
            assert_eq!(is_chosen(None, id), expected, "{id}: the default");
            assert_eq!(is_chosen(Some(""), id), expected, "{id}: an empty kept text is the default too");
            // a person's explicit word beats the default both ways
            assert!(is_chosen(Some(id), id), "{id}: chosen by the person");
            let back = with(None, id, false).unwrap();
            assert!(!is_chosen(Some(&back), id), "{id}: the person went back to the usual screen ({back})");
            // an opt-out of one app leaves every other app as it was
            for other in IDS.iter().filter(|o| **o != id) {
                assert_eq!(is_chosen(Some(&back), other), !STAY_OPT_IN.contains(other), "{id} off changed {other}");
            }
            let again = with(Some(&back), id, true).unwrap();
            assert!(is_chosen(Some(&again), id) && !again.contains("classic-"), "{id}: on again leaves no stale word ({again})");
        }
        // the list and the reasons the module keeps are the same seven
        let kept: Vec<&str> = OPT_IN.iter().map(|o| o.0).collect();
        assert_eq!(kept, STAY_OPT_IN);
        assert!(OPT_IN.iter().all(|o| IDS.contains(&o.0) && o.1.len() > 20 && o.1.ends_with('.')), "each opt-in app says why in a sentence");
    }

    #[test]
    fn the_master_off_sends_every_default_app_back_and_the_master_on_again_brings_them_all_forward() {
        let off = clear_all(None);
        for id in IDS {
            assert!(!is_chosen(Some(&off), id), "{id} is on after the master was turned off ({off})");
        }
        assert!(!all_chosen(Some(&off)));
        let on = set_all(Some(&off));
        assert_eq!(on, IDS.join(" "));
        assert!(all_chosen(Some(&on)));
        // the master reads off by default (the apps that wait for the person are off), the sentence names every app
        assert!(!all_chosen(None));
        assert!(describe(None).contains("EDIT: the SDK version") && describe(None).contains("CLI: the usual screen"));
    }

    #[test]
    fn every_id_has_its_words_in_the_same_order() {
        assert_eq!(INFO.len(), IDS.len());
        assert_eq!(WORDS.len(), IDS.len());
        for (i, id) in IDS.iter().enumerate() {
            assert_eq!(INFO[i].0, *id, "INFO row {i} is for {} but IDS has {id}", INFO[i].0);
            assert!(!INFO[i].1.is_empty() && INFO[i].2.len() > 20, "{id} has no name or no line");
            let (key, label, help) = row(id).unwrap();
            assert_eq!(key, format!("sdk_{id}"));
            assert_eq!(label, label_of(WORDS[i]));
            assert!(!label.contains("UI SDK") && !label.contains("version") && !help.contains("UI SDK"), "{label} {help}");
            assert!(help.ends_with('.'));
        }
        assert_eq!(rows().len(), IDS.len());
        assert!(row("markdown").is_none());
        assert!(set_tool_description().contains("store") && set_tool_description().contains("dash") && read_tool_description().contains("K8S"));
        assert!(search_words().contains("store") && search_words().contains("k8s") && search_words().contains("flows"));
    }

    #[test]
    fn nothing_is_chosen_until_the_person_says_so_and_only_known_apps_count() {
        // owner 2026-12-16 (before: only SETTINGS, CHAT, STORE and CALENDAR, F-SDK-7503 / F-SDK-3506): every app but the seven of OPT_IN is on by default; those wait for the person
        let defaults = vec!["edit", "calendar", "chat", "settings", "doctor", "remote", "scan", "devtools", "checkup", "system", "disks", "pdf", "mesh", "rag", "inbox", "k8s", "store", "flows", "git", "dash"];
        assert_eq!(chosen(None), defaults);
        assert_eq!(chosen(Some("")), defaults);
        assert_eq!(default_ids(), defaults);
        let mut with_cli = defaults.clone();
        with_cli.insert(1, "cli");
        assert_eq!(chosen(Some("cli edit edit nonsense markdown")), with_cli);
        assert!(is_chosen(Some("cli"), "cli") && is_chosen(Some("cli"), "edit") && !is_chosen(None, "cli") && is_chosen(None, "edit"));
    }

    #[test]
    fn settings_is_the_sdk_version_by_default_and_the_person_can_go_back_and_forth() {
        assert!(is_chosen(None, "settings") && is_chosen(Some(""), "settings"));
        // off: one word that says "the person went back to the usual screen"; it is kept, and the other apps are not touched
        let off = with(Some("cli"), "settings", false).unwrap();
        assert_eq!(off, "cli classic-settings");
        assert!(!is_chosen(Some(&off), "settings") && is_chosen(Some(&off), "cli"));
        let mut rest = default_ids();
        rest.retain(|i| *i != "settings");
        rest.insert(1, "cli");
        assert_eq!(chosen(Some(&off)), rest);
        // on again: the opt-out word goes, the choice is the default again (no stale word)
        let on = with(Some(&off), "settings", true).unwrap();
        assert_eq!(on, "cli settings");
        assert!(is_chosen(Some(&on), "settings"));
        // an opt-out word of an app that is waiting for the person (not on by default) is not a thing: it never turns that app on or off
        assert!(!is_chosen(Some("classic-cli"), "cli") && is_chosen(Some("cli classic-cli"), "cli"));
        assert_eq!(with(None, "cli", false).unwrap(), "", "an app that waits has nothing to opt out of");
        // the sentence says so
        assert!(describe(None).contains("SETTINGS: the SDK version"));
        assert!(describe(Some("classic-settings")).contains("SETTINGS: the usual screen"));
    }

    #[test]
    fn chat_is_the_sdk_version_by_default_and_classic_chat_goes_back_without_touching_settings() {
        // F-SDK-3506: the SDK Chat is the chat of everyone until the person says classic-chat
        assert!(is_chosen(None, "chat") && is_chosen(Some(""), "chat"));
        let off = with(None, "chat", false).unwrap();
        assert_eq!(off, "classic-chat");
        assert!(!is_chosen(Some(&off), "chat") && is_chosen(Some(&off), "settings"));
        // going back for SETTINGS keeps the word for CHAT, and the other way round
        assert_eq!(with(Some(&off), "settings", false).unwrap(), "classic-chat classic-settings");
        assert_eq!(with(Some("classic-chat classic-settings"), "chat", true).unwrap(), "chat classic-settings", "on again drops the opt-out word, like SETTINGS");
        assert!(describe(Some("classic-chat")).contains("CHAT: the usual screen"));
    }

    #[test]
    fn calendar_is_the_sdk_version_by_default_and_classic_calendar_goes_back_without_touching_the_rest() {
        // F-SDK-9996 (owner D-TRIAGE-4, answer 6): the SDK Calendar is the calendar of everyone until the person says classic-calendar
        assert!(is_chosen(None, "calendar") && is_chosen(Some(""), "calendar"));
        let off = with(None, "calendar", false).unwrap();
        assert_eq!(off, "classic-calendar");
        assert!(!is_chosen(Some(&off), "calendar") && is_chosen(Some(&off), "chat") && is_chosen(Some(&off), "store"));
        assert_eq!(with(Some("classic-chat classic-calendar"), "calendar", true).unwrap(), "calendar classic-chat", "on again drops the opt-out word");
        assert!(describe(Some("classic-calendar")).contains("CALENDAR: the usual screen") && describe(None).contains("CALENDAR: the SDK version"));
    }

    #[test]
    fn store_is_the_sdk_version_by_default_and_classic_store_goes_back_without_touching_the_rest() {
        // F-SDK-9999l (owner 2026-12-08): the SDK Store, with its Setup page, is the store of everyone until the person says classic-store
        assert!(is_chosen(None, "store") && is_chosen(Some(""), "store"));
        let off = with(None, "store", false).unwrap();
        assert_eq!(off, "classic-store");
        assert!(!is_chosen(Some(&off), "store") && is_chosen(Some(&off), "chat") && is_chosen(Some(&off), "settings"));
        assert_eq!(with(Some("classic-chat classic-store"), "store", true).unwrap(), "store classic-chat", "on again drops the opt-out word, like CHAT");
        assert!(describe(None).contains("STORE: the SDK version") && describe(Some("classic-store")).contains("STORE: the usual screen"));
        // a person who had chosen the SDK store before keeps it
        assert!(is_chosen(Some("store"), "store"));
    }

    #[test]
    fn the_master_switch_off_sends_settings_back_to_the_usual_screen_and_on_brings_it_forward() {
        let off = clear_all(Some(&set_all(None)));
        assert_eq!(off, default_ids().iter().map(|d| opt_out_word(d)).collect::<Vec<_>>().join(" "), "one opt-out word for each app that is on by default, in the order of IDS");
        assert!(off.starts_with("classic-edit classic-calendar classic-chat classic-settings ") && !off.contains("classic-cli"));
        assert!(!is_chosen(Some(&off), "settings") && !is_chosen(Some(&off), "chat") && !all_chosen(Some(&off)));
        assert_eq!(set_all(Some(&off)), IDS.join(" "), "the master on drops the opt-out word");
        assert!(all_chosen(Some(&set_all(Some(&off)))));
    }

    #[test]
    fn switching_one_app_leaves_the_other_and_keeps_a_fixed_order() {
        let a = with(None, "cli", true).unwrap();
        assert_eq!(a, "cli");
        let b = with(Some(&a), "edit", true).unwrap();
        assert_eq!(b, "edit cli");
        // EDIT is on by default now (owner 2026-12-16), so taking it back is written as one opt-out word; CLI waits for the person, so taking it back writes nothing
        assert_eq!(with(Some(&b), "edit", false).unwrap(), "cli classic-edit");
        assert_eq!(with(Some(&b), "cli", true).unwrap(), "edit cli", "on twice is still on once");
        assert_eq!(with(Some(&b), "cli", false).unwrap(), "edit");
        assert!(with(None, "markdown", true).unwrap_err().contains("edit, cli, calendar, runs, chat, settings, widgets, doctor, cameras, linuxwin, remote, scan, devtools, checkup, system, disks, pdf, mesh, rag, inbox, tales, k8s, lab, store, flows, git and dash"));
    }

    #[test]
    fn the_master_sets_every_id_and_reads_on_only_when_every_id_is_on() {
        let all = set_all(None);
        assert_eq!(all, IDS.join(" "), "every id of the list, in its order");
        assert!(all_chosen(Some(&all)) && !all_chosen(None) && !all_chosen(Some("edit cli")));
        // one app off, the master reads off; the per-app switch of that app brings it back
        let one_off = with(Some(&all), "cli", false).unwrap();
        assert!(!all_chosen(Some(&one_off)) && is_chosen(Some(&one_off), "edit"));
        assert!(all_chosen(Some(&with(Some(&one_off), "cli", true).unwrap())));
    }

    #[test]
    fn clearing_the_master_removes_every_id_and_keeps_words_that_are_not_apps() {
        let all = set_all(None);
        // the apps on by default need one opt-out word each to be off (they are not stored app ids)
        let outs = default_ids().iter().map(|d| opt_out_word(d)).collect::<Vec<_>>().join(" ");
        assert_eq!(clear_all(Some(&all)), outs);
        assert!(!all_chosen(Some(&clear_all(Some(&all)))) && chosen(Some(&clear_all(Some(&all)))).is_empty());
        assert_eq!(clear_all(Some("edit nonsense")), format!("nonsense {outs}"));
        assert_eq!(clear_all(None), outs);
    }

    #[test]
    fn the_master_row_is_named_and_is_not_one_of_the_per_app_rows() {
        assert_eq!(MASTER.0, "sdk_all");
        assert_eq!(MASTER.1, "Use the new screens everywhere (experimental)");
        assert!(MASTER.2.ends_with('.') && MASTER.2.len() > 20);
        assert!(row("all").is_none() && rows().len() == IDS.len(), "the master is not a row of the list");
        assert!(!IDS.contains(&"all"), "no app is called all, so the chat tool can use it");
        // KI-26200 / KI-8040: nothing the person reads says "UI SDK" or "version"
        let shown = [MASTER.1.to_string(), MASTER.2.to_string(), read_tool_description().to_string(), set_tool_description().to_string(), with(None, "nothing-like-this", true).unwrap_err()];
        for t in &shown {
            assert!(!t.contains("UI SDK") && !t.contains("version"), "{t}");
        }
    }

    #[test]
    fn the_sentence_names_every_app_with_the_version_that_opens() {
        let sentence = |on: &[&str]| format!("{}.", IDS.iter().map(|id| format!("{}: {}", id.to_uppercase(), if on.contains(id) { "the SDK version" } else { "the usual screen" })).collect::<Vec<_>>().join(". "));
        assert_eq!(describe(None), sentence(&default_ids()));
        let mut with_cli = default_ids();
        with_cli.push("cli");
        assert_eq!(describe(Some("cli")), sentence(&with_cli));
        assert!(describe(None).starts_with("EDIT: the SDK version. CLI: the usual screen. CALENDAR: the SDK version. RUNS: the usual screen. CHAT: the SDK version."));
    }

    #[test]
    fn the_host_files_entries_open_the_sdk_app_unless_the_person_kept_off() {
        assert!(hostfiles_is_sdk(None) && hostfiles_is_sdk(Some("on")) && hostfiles_is_sdk(Some("")) && hostfiles_is_sdk(Some("nonsense")));
        assert!(!hostfiles_is_sdk(Some("off")), "an earlier choice of the usual dialog is kept");
        assert!(describe_hostfiles(None).ends_with("the SDK app."));
        assert!(describe_hostfiles(Some("off")).ends_with("the usual dialog."));
    }
}

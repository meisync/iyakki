//! Which SDK version of an app the person chose (F-SDK-34): EDIT and CLI each have an old screen and a version written on the UI SDK
//! (`iyakki-app-edit`, `iyakki-app-terminal`). The old screens stay; this is the person's own choice between them, kept as one line of
//! words in the core's app data (`app` [`APP`], key [`KEY`], for the person), so the shell, the Settings page and the chat tool read
//! and write the same text. Nothing is chosen until the person says so: the old screen is the default.

/// The app data namespace and key the choice is kept under.
pub const APP: &str = "shell";
pub const KEY: &str = "sdk-apps";

/// The apps that have an SDK version, as the app ids the shell and the policy know.
/// `widgets` is the component test bench (crate `iyakki-app-widgets`): it opens in place of SAMPLE.
/// `linuxwin` is LINUX WINDOW on the SDK (crate `iyakki-app-linuxwin`).
pub const IDS: [&str; 31] = ["edit", "cli", "calendar", "radio", "runs", "runlog", "chat", "settings", "widgets", "doctor", "cameras", "linuxwin", "remote", "scan", "devtools", "checkup", "system", "learn", "voice", "disks", "pdf", "mesh", "rag", "inbox", "tales", "k8s", "lab", "store", "flows", "git", "dash"];

/// The words of each app in [`IDS`], in the same order: (id, the name in capitals the Settings row shows, one line of what the SDK version is). ONE table
/// in ONE place: the Appearance page and the chat tool are built from it, so an app added to [`IDS`] cannot be left without a switch (the length of the
/// array is the length of [`IDS`], and the test `every_id_has_its_words_in_the_same_order` fails when the two differ).
pub const INFO: [(&str, &str, &str); 31] = [
    ("edit", "EDIT", "The editor written on the UI SDK: pinch changes the text size; the usual one stays."),
    ("cli", "CLI", "The command line written on the UI SDK, with the whole-session terminal; the usual one stays."),
    ("calendar", "CALENDAR", "The calendar written on the UI SDK; the usual one stays."),
    ("radio", "RADIO", "The radio written on the UI SDK, stations in a searchable list; the usual one stays."),
    ("runs", "RUNS", "The small runs screen written on the UI SDK (not the full timeline); the usual one stays."),
    ("runlog", "RUNS full screen", "The full RUNS screen (timeline, integrity check, jobs) written on the UI SDK; the usual one stays."),
    ("chat", "CHAT", "The small chat written on the UI SDK (not the full chat screen); the usual one stays."),
    ("settings", "SETTINGS", "Settings written on the UI SDK; areas without a panel open the usual Settings; the usual one stays."),
    ("widgets", "WIDGETS test bench", "The component test bench written on the UI SDK: try every widget by hand and report issues; it opens in place of SAMPLE."),
    ("doctor", "DOCTOR", "What is wrong with this computer, each with one safe fix button, written on the UI SDK; the usual one stays."),
    ("cameras", "CAMERAS", "The live camera grid, snapshots and moving a camera, written on the UI SDK; the usual one stays."),
    ("linuxwin", "LINUX WINDOW", "The graphical Linux program in a window, written on the UI SDK; the usual one stays."),
    ("remote", "REMOTE files", "SFTP and FTPS servers, browse, upload and download, written on the UI SDK; the usual one stays."),
    ("scan", "SCAN", "The network scan written on the UI SDK; the usual one stays."),
    ("devtools", "DEVTOOLS", "The developer tools (JSON, Base64, hashes, regex, diff and more) written on the UI SDK; the usual one stays."),
    ("checkup", "CHECKUP", "The guided hardware self-test written on the UI SDK; the usual one stays."),
    ("system", "SYSTEM", "The system overview written on the UI SDK; the usual one stays."),
    ("learn", "LEARN", "Study plans and quizzes written on the UI SDK; the usual one has the written lessons and stays."),
    ("voice", "VOICE", "Voice (speech, dictation and the recorder) written on the UI SDK; the usual one stays."),
    ("disks", "DISKS", "Drives: mount, unmount and eject, written on the UI SDK; the usual one stays."),
    ("pdf", "PDF", "The PDF viewer written on the UI SDK; the usual one stays."),
    ("mesh", "MESH", "The paired computers written on the UI SDK; the usual one stays."),
    ("rag", "RAG", "Search in your own documents written on the UI SDK; the usual one stays."),
    ("inbox", "INBOX", "The inbox written on the UI SDK; the usual one stays."),
    ("tales", "TALES", "Stories, the consent card and the sound check, written on the UI SDK; the usual one has the pictures and stays."),
    ("k8s", "K8S", "The cluster screen written on the UI SDK; the usual one stays."),
    ("lab", "LAB", "The model lab written on the UI SDK; the usual one stays."),
    ("store", "STORE", "The store written on the UI SDK; the usual one stays."),
    ("flows", "FLOWS", "Flows written on the UI SDK; the usual editor, graph and board stay."),
    ("git", "GIT", "The Git repositories browser written on the UI SDK; the usual one stays."),
    ("dash", "DASH", "The dashboard written on the UI SDK; the usual one stays."),
];

/// The Settings switch of an app: its key (`sdk_<id>`), its label (`<NAME> version (experimental)`) and its line; `None` for an id that has no version.
pub fn row(id: &str) -> Option<(String, String, String)> {
    INFO.iter().find(|i| i.0 == id).map(|(id, name, help)| (format!("sdk_{id}"), format!("{name} version (experimental)"), (*help).to_string()))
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
    T.get_or_init(|| format!("Say which of {} opens as its version written on the UI SDK (experimental) and which as the usual screen.", IDS.iter().map(|i| i.to_uppercase()).collect::<Vec<_>>().join(", ")))
}

/// The description of the chat tool that switches one app (built from [`INFO`]).
pub fn set_tool_description() -> &'static str {
    static T: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let names = INFO.iter().map(|i| i.1).collect::<Vec<_>>().join(", ");
        format!("Choose, for any of {names} (ids: {}), the version written on the UI SDK (experimental) or the usual screen. It applies the next time the app is opened. The person approves a card first.", ids_text())
    })
}

/// The words the Settings search matches the Appearance page on, so a person typing an app name finds the switch.
pub fn search_words() -> String {
    format!("experimental sdk version {}", IDS.join(" "))
}

/// The ids named in the kept text (only known ids, each once, in the order of [`IDS`]).
pub fn chosen(text: Option<&str>) -> Vec<&'static str> {
    let words: Vec<&str> = text.unwrap_or("").split_whitespace().collect();
    IDS.iter().copied().filter(|id| words.contains(id)).collect()
}

/// Whether `id` is chosen in the kept text.
pub fn is_chosen(text: Option<&str>, id: &str) -> bool {
    chosen(text).contains(&id)
}

/// The text to keep after `id` is switched `on` or off; an unknown id is refused.
pub fn with(text: Option<&str>, id: &str, on: bool) -> Result<String, String> {
    if !IDS.contains(&id) {
        return Err(format!("only {} have a version on the UI SDK", ids_text()));
    }
    let mut now = chosen(text);
    now.retain(|i| *i != id);
    if on {
        now.push(IDS.iter().copied().find(|i| *i == id).unwrap_or(IDS[0]));
    }
    now.sort_by_key(|i| IDS.iter().position(|x| x == i));
    Ok(now.join(" "))
}

/// One sentence for the person: what is chosen.
pub fn describe(text: Option<&str>) -> String {
    let c = chosen(text);
    let one = |id: &str| format!("{}: {}", id.to_uppercase(), if c.contains(&id) { "the SDK version" } else { "the usual screen" });
    format!("{}.", IDS.iter().map(|id| one(id)).collect::<Vec<_>>().join(". "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_has_its_words_in_the_same_order() {
        assert_eq!(INFO.len(), IDS.len());
        for (i, id) in IDS.iter().enumerate() {
            assert_eq!(INFO[i].0, *id, "INFO row {i} is for {} but IDS has {id}", INFO[i].0);
            assert!(!INFO[i].1.is_empty() && INFO[i].2.len() > 20, "{id} has no name or no line");
            let (key, label, help) = row(id).unwrap();
            assert_eq!(key, format!("sdk_{id}"));
            assert!(label.ends_with(" version (experimental)"), "{label}");
            assert!(help.ends_with('.'));
        }
        assert_eq!(rows().len(), IDS.len());
        assert!(row("markdown").is_none());
        assert!(set_tool_description().contains("store") && set_tool_description().contains("dash") && read_tool_description().contains("K8S"));
        assert!(search_words().contains("store") && search_words().contains("k8s") && search_words().contains("flows"));
    }

    #[test]
    fn nothing_is_chosen_until_the_person_says_so_and_only_known_apps_count() {
        assert!(chosen(None).is_empty() && chosen(Some("")).is_empty());
        assert_eq!(chosen(Some("cli edit edit nonsense markdown")), vec!["edit", "cli"]);
        assert!(is_chosen(Some("cli"), "cli") && !is_chosen(Some("cli"), "edit") && !is_chosen(None, "edit"));
    }

    #[test]
    fn switching_one_app_leaves_the_other_and_keeps_a_fixed_order() {
        let a = with(None, "cli", true).unwrap();
        assert_eq!(a, "cli");
        let b = with(Some(&a), "edit", true).unwrap();
        assert_eq!(b, "edit cli");
        assert_eq!(with(Some(&b), "edit", false).unwrap(), "cli");
        assert_eq!(with(Some(&b), "cli", true).unwrap(), "edit cli", "on twice is still on once");
        assert_eq!(with(Some(&b), "cli", false).unwrap(), "edit");
        assert!(with(None, "markdown", true).unwrap_err().contains("edit, cli, calendar, radio, runs, runlog, chat, settings, widgets, doctor, cameras, linuxwin, remote, scan, devtools, checkup, system, learn, voice, disks, pdf, mesh, rag, inbox, tales, k8s, lab, store, flows, git and dash"));
    }

    #[test]
    fn the_sentence_names_both_apps() {
        assert_eq!(describe(None), "EDIT: the usual screen. CLI: the usual screen. CALENDAR: the usual screen. RADIO: the usual screen. RUNS: the usual screen. RUNLOG: the usual screen. CHAT: the usual screen. SETTINGS: the usual screen. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. LEARN: the usual screen. VOICE: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the usual screen. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen.");
        assert_eq!(describe(Some("cli")), "EDIT: the usual screen. CLI: the SDK version. CALENDAR: the usual screen. RADIO: the usual screen. RUNS: the usual screen. RUNLOG: the usual screen. CHAT: the usual screen. SETTINGS: the usual screen. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. LEARN: the usual screen. VOICE: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the usual screen. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen.");
    }
}

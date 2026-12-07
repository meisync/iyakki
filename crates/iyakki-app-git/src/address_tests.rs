//! Tests of "Clone from address…" (`address.rs`) over the in-memory port: the kinds of address the form understands, the refusals in words (http://, a
//! token in the address, a text that is not an address, an SSH address with no key), the card with the folder it makes, the host key question before a
//! copy, a refused host that copies nothing, a trusted one that does, a local folder, and the button that opens the clone as an AI IDE workspace.

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::git::HostAsk;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn host(mem: &MemGit) -> Host<GitApp> {
    Host::new(GitApp::new(Box::new(mem.clone())), Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() }, Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn key(h: &mut Host<GitApp>, c: char) {
    h.event(&UiEvent::Key(UiKey::Char(c)));
}

fn press(h: &mut Host<GitApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn typed(h: &mut Host<GitApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn words(h: &mut Host<GitApp>) -> String {
    h.record().texts().join(" ")
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

/// Taps the control whose name is exactly `name` (a card's "Clone" is not the page's "Clone from address…").
fn tap_exact(h: &mut Host<GitApp>, name: &str) {
    let l = h.record();
    let found = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None });
    let (x, y) = found.unwrap_or_else(|| panic!("no control named {name}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn tap_like(h: &mut Host<GitApp>, part: &str) {
    let l = h.record();
    let found = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { hit.name.contains(part).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None });
    let (x, y) = found.unwrap_or_else(|| panic!("no control named like {part}: {:?}", names(&l)));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// Walk the clock forward so a job that is on its way is asked about again.
fn wait(h: &mut Host<GitApp>, rounds: u64) {
    for i in 1..=rounds {
        h.tick(i * 500);
    }
}

fn nets(mem: &MemGit) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("start-net ")).collect()
}

fn open_form(h: &mut Host<GitApp>) {
    key(h, 'C');
    assert_eq!(h.app.question().as_deref(), Some("Clone from address"), "C opens the form");
}

/// What the preview says about one address (a new screen each time, so the text is the only thing read).
fn understood(addr: &str) -> String {
    let mem = MemGit::demo();
    mem.set_ssh_key("git.example.org");
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, addr);
    words(&mut h)
}

#[test]
fn the_form_says_what_kind_of_address_each_form_is() {
    assert!(understood("https://git.example.org/team/web-app.git").contains("Understood as https, host git.example.org"));
    assert!(understood("git@git.example.org:team/tools.git").contains("Understood as ssh (scp-style: user@host:path), host git.example.org"));
    assert!(understood("ssh://git@git.example.org/team/tools.git").contains("Understood as ssh (ssh://), host git.example.org"));
    assert!(understood("/srv/repos/notes").contains("Understood as local folder"));
    assert!(understood("https://git.example.org/team/web-app").contains("https"), "a path without .git is still an address");
}

#[test]
fn http_and_a_token_in_the_address_and_a_text_that_is_no_address_are_refused_in_words_and_nothing_is_sent() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "http://git.example.org/team/web.git");
    press(&mut h, UiKey::Enter);
    assert!(words(&mut h).contains("http:// is not encrypted; use the https:// address"), "{}", words(&mut h));
    assert_eq!(h.app.question().as_deref(), Some("Clone from address"), "the form stays open with the sentence");
    assert!(nets(&mem).is_empty());

    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "https://tester:s3cret@git.example.org/team/web.git");
    press(&mut h, UiKey::Enter);
    assert!(words(&mut h).contains("a password or token cannot be part of an address"), "the refusal is said in words");
    assert!(nets(&mem).is_empty());

    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "notanaddress");
    press(&mut h, UiKey::Enter);
    assert!(words(&mut h).contains("that is not a repository address"), "{}", words(&mut h));
    assert!(nets(&mem).is_empty());
}

#[test]
fn an_ssh_address_with_no_key_for_its_host_says_where_to_set_one_and_nothing_is_sent() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "git@nokey.example.org:team/tools.git");
    press(&mut h, UiKey::Enter);
    let t = words(&mut h);
    assert!(t.contains("no key is set for this host: Settings → Developer → Git and SSH keys"), "{t}");
    assert_eq!(h.app.question().as_deref(), Some("Clone from address"));
    assert!(nets(&mem).is_empty());
}

#[test]
fn the_card_shows_the_folder_the_address_gives_and_a_typed_folder_wins() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "https://git.example.org/team/web-app.git");
    press(&mut h, UiKey::Enter);
    let t = words(&mut h);
    assert!(t.contains("Clone https://git.example.org/team/web-app.git into Repositories/web-app on this computer."), "{t}");
    assert!(t.contains("Branch: the default branch; history: all of it.") && t.contains("Submodules: not cloned."), "{t}");
    assert!(t.contains("nothing on the host changes"), "{t}");
    press(&mut h, UiKey::Esc);
    assert!(nets(&mem).is_empty(), "Esc on the card copies nothing");

    // the folder field is editable: Tab twice reaches it, a typed part is added to the name
    open_form(&mut h);
    typed(&mut h, "https://git.example.org/team/web-app.git");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "-2");
    press(&mut h, UiKey::Enter);
    assert!(words(&mut h).contains("into Repositories/web-app-2 on this computer."), "{}", words(&mut h));
}

#[test]
fn a_host_you_have_not_trusted_is_asked_first_and_a_refusal_copies_nothing() {
    let mem = MemGit::demo();
    mem.set_ssh_key("git.example.org");
    mem.ask_host_key(HostAsk { host: "git.example.org".into(), port: 22, fingerprints: vec!["ssh-ed25519 SHA256:abcd".into()] });
    let mut h = host(&mem);
    let before = h.app.clone_names();
    open_form(&mut h);
    typed(&mut h, "git@git.example.org:team/tools.git");
    press(&mut h, UiKey::Enter);
    let card = words(&mut h);
    assert!(card.contains("Clone from this address?") && card.contains("your SSH key from your vault, for git.example.org"), "{card}");
    assert!(card.contains("The host key is shown for you to compare before anything is copied"), "{card}");
    tap_exact(&mut h, "Clone");
    assert_eq!(nets(&mem).len(), 1, "the job starts after the yes");
    wait(&mut h, 1);
    assert_eq!(h.app.question().as_deref(), Some("host key"), "the host key is shown before anything is cloned");
    let t = words(&mut h);
    assert!(t.contains("A new host: git.example.org") && t.contains("SHA256:abcd"), "{t}");
    press(&mut h, UiKey::Esc);
    wait(&mut h, 8);
    assert!(h.app.status().unwrap().0.contains("did not trust git.example.org") && !h.app.status().unwrap().1, "{:?}", h.app.status());
    assert_eq!(h.app.clone_names(), before, "a refused host copies nothing");
}

#[test]
fn a_trusted_host_is_cloned_into_the_folder_the_card_named() {
    let mem = MemGit::demo();
    mem.set_ssh_key("git.example.org");
    mem.ask_host_key(HostAsk { host: "git.example.org".into(), port: 22, fingerprints: vec!["ssh-ed25519 SHA256:abcd".into()] });
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "git@git.example.org:team/tools.git");
    press(&mut h, UiKey::Enter);
    tap_exact(&mut h, "Clone");
    wait(&mut h, 1);
    assert_eq!(h.app.question().as_deref(), Some("host key"));
    press(&mut h, UiKey::Enter);
    assert!(mem.asked().contains(&"decide trust".to_string()));
    wait(&mut h, 8);
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Cloned git@git.example.org:team/tools.git into Repositories/tools."));
    assert!(h.app.clone_names().contains(&"tools".to_string()), "{:?}", h.app.clone_names());
}

#[test]
fn a_local_folder_clones_with_the_fake_and_the_button_opens_it_as_a_workspace() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    assert!(names(&h.record()).iter().any(|n| n.contains("Clone from address")), "the clones page has the visible button");
    tap_like(&mut h, "Clone from address");
    assert_eq!(h.app.question().as_deref(), Some("Clone from address"));
    typed(&mut h, "/srv/repos/notes");
    press(&mut h, UiKey::Enter);
    assert!(words(&mut h).contains("into Repositories/notes on this computer."));
    tap_exact(&mut h, "Clone");
    wait(&mut h, 8);
    assert!(h.app.clone_names().contains(&"notes".to_string()), "{:?}", h.app.clone_names());
    assert!(names(&h.record()).iter().any(|n| n.contains("Open as AI IDE workspace")), "the button appears after a clone that ran well");
    tap_like(&mut h, "Open as AI IDE workspace");
    assert!(mem.asked().contains(&"workspace notes".to_string()), "{:?}", mem.asked());
    assert!(h.app.status().unwrap().0.contains("notes is an AI IDE workspace now"), "{:?}", h.app.status());
    assert!(!names(&h.record()).iter().any(|n| n.contains("Open as AI IDE workspace")), "the button goes once it is done");
}

#[test]
fn c_opens_the_form_from_a_clone_too_and_a_failed_clone_offers_no_workspace() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("website"));
    open_form(&mut h);
    press(&mut h, UiKey::Esc);
    // a failing clone: nothing is registered
    let mem = MemGit::demo();
    mem.fail_job("the host closed the connection");
    let mut h = host(&mem);
    open_form(&mut h);
    typed(&mut h, "/srv/repos/broken");
    press(&mut h, UiKey::Enter);
    tap_exact(&mut h, "Clone");
    wait(&mut h, 8);
    assert!(h.app.status().unwrap().0.contains("the host closed the connection"), "{:?}", h.app.status());
    assert!(!names(&h.record()).iter().any(|n| n.contains("Open as AI IDE workspace")));
    assert!(!mem.asked().iter().any(|a| a.starts_with("workspace ")));
}

/// F-SDK-7900: the button "Open in the AI IDE" is on ANY open clone of the Repositories folder (not only the clone just made from an address),
/// and it goes through the port's `open_as_workspace` with the clone's own folder name, never one the screen types.
#[test]
fn any_open_clone_has_the_open_in_the_ai_ide_button_and_it_registers_that_clone_only() {
    let mem = MemGit::demo();
    let mut h = host(&mem);
    assert!(!names(&h.record()).iter().any(|n| n.contains("Open in the AI IDE")), "the list of clones has no such button: no clone is open");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.open_name(), Some("website"));
    tap_exact(&mut h, "More");
    assert!(names(&h.record()).iter().any(|n| n.contains("Open in the AI IDE")), "an open clone offers the button on its page of other actions: {:?}", names(&h.record()));
    tap_like(&mut h, "Open in the AI IDE");
    assert_eq!(mem.asked().iter().filter(|a| a.starts_with("workspace ")).cloned().collect::<Vec<_>>(), vec!["workspace website".to_string()]);
    assert!(h.app.status().unwrap().0.contains("website is an AI IDE workspace now"), "{:?}", h.app.status());
    // asking again says it is one already and registers nothing twice
    tap_exact(&mut h, "More");
    tap_like(&mut h, "Open in the AI IDE");
    assert!(h.app.status().unwrap().0.contains("already an AI IDE workspace"), "{:?}", h.app.status());
}

#[test]
fn the_form_source_keeps_the_sdk_rules() {
    let code = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("address.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "address.rs has styling numbers:\n{}", bad.join("\n"));
    let body = code.split("#[cfg(test)]").next().unwrap();
    for word in ["rgb(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_shared", "iyakki_git_model", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!body.contains(word), "address.rs contains `{word}`: the machine is reached only through the port");
    }
}

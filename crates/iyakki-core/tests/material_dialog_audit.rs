//! F-SDK-3902 and F-SDK-815 (lane M1, 2026-12-02): the screens of the older pixel toolkit that show a dialog or a panel of their own are routed through the
//! one Material painter (`fx::modal`, `fx::modal_panel`, `fx::own_panel` or `chrome::dialog`, which ask `iyakki-uikit::chrome` first), so a chosen Material
//! flavour reaches them with no code of their own. This test reads the sources of every screen the two rows name and fails when one of them no longer calls
//! the painter (a dialog drawn with a bare `rrect` would silently stay Classic in every flavour).
//!
//! It is a source check: it proves the route, not the look. The look of each (a picture in four flavours) is the Test side of the rows and is not claimed here.
//! To remove: this file.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The painter calls that put a panel through the Material painter.
const ROUTES: [&str; 4] = ["fx::modal(", "fx::modal_panel(", "fx::own_panel(", "chrome::dialog("];

/// (the screen the rows name, its source file, what that file must call at least once)
/// The chat link card, the IDE notes delete question and the IDE git connect question moved onto the SDK Material `Dialog` through
/// `iyakki-apps::gfx_dialog::GfxCards` (F-SDK-811b, lane implC 2026-12-09), so they no longer call the older painter and are not listed.
const SCREENS: [(&str, &str); 11] = [
    ("host files dialog (tile)", "crates/iyakki-tile-hostfiles/src/lib.rs"),
    ("bluetooth consent and scan dialogs", "crates/iyakki-apps/src/apps/bluetooth_page.rs"),
    ("chat consent popovers", "crates/iyakki-apps/src/apps/chat.rs"),
    ("IDE git clone and repositories dialogs", "crates/iyakki-apps/src/apps/ide_git_ui.rs"),
    ("inbox consent (tile)", "crates/iyakki-tile-inbox/src/consent.rs"),
    ("inbox app dialogs (tile)", "crates/iyakki-tile-inbox/src/app.rs"),
    ("data: the picker and the confirm card (toolkit widgets)", "crates/iyakki-uikit/src/widgets.rs"),
    ("disks tile modals", "crates/iyakki-tile-disks/src/ui.rs"),
    ("store tile modals", "crates/iyakki-tile-store/src/store_manage.rs"),
    ("git tile modals", "crates/iyakki-tile-git/src/git_tile_ui.rs"),
    ("flows tile modals", "crates/iyakki-tile-flows/src/flows_view.rs"),
];

#[test]
fn every_screen_the_material_dialog_rows_name_draws_its_panel_through_the_one_painter() {
    let mut missing = Vec::new();
    for (what, file) in SCREENS {
        let text = std::fs::read_to_string(root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        if !ROUTES.iter().any(|r| text.contains(r)) {
            missing.push(format!("{what} ({file})"));
        }
    }
    assert!(missing.is_empty(), "these screens no longer call fx::modal, fx::modal_panel, fx::own_panel or chrome::dialog: {missing:?}");
}

#[test]
fn the_painter_itself_asks_the_material_chrome_first() {
    let fx = std::fs::read_to_string(root().join("crates/iyakki-uikit/src/fx.rs")).unwrap();
    for f in ["pub fn modal_panel(", "pub fn own_panel("] {
        let at = fx.find(f).unwrap_or_else(|| panic!("{f} is gone"));
        let body = &fx[at..fx[at..].find("\n}\n").map(|e| at + e).unwrap_or(fx.len())];
        assert!(body.contains("chrome::on()"), "{f} no longer asks the Material chrome first");
    }
}

// ---- the chat-tool check per screen (F-SDK-3902, F-SDK-815): every screen of the list has a chat tool that does what its dialog asks ----

/// Every chat tool name that a source of the chat layer, the agent, the shared crate or an SDK app crate writes as a string literal.
fn tool_names() -> std::collections::BTreeSet<String> {
    fn walk(dir: &Path, out: &mut std::collections::BTreeSet<String>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if name.ends_with("_tests.rs") || name == "tests.rs" {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                for part in text.split('"').skip(1).step_by(2) {
                    if !part.is_empty() && part.len() < 48 && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                        out.insert(part.to_string());
                    }
                }
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for d in ["crates/iyakki-chatrun/src", "crates/iyakki-agent/src", "crates/iyakki-shared/src"] {
        walk(&root().join(d), &mut out);
    }
    // the tools of the SDK apps are declared in their own crates (`ToolSpec::new("name", ...)`)
    for e in std::fs::read_dir(root().join("crates")).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with("iyakki-app-") {
            walk(&e.path().join("src"), &mut out);
        }
    }
    out
}

/// (the screen, one chat tool that does what its dialog asks)
const SCREEN_TOOLS: [(&str, &str); 9] = [
    ("host files dialog (tile)", "hostfiles_browse"),
    ("inbox consent and dialogs (tile)", "inbox_approvals_list"),
    ("bluetooth consent and scan dialogs", "bluetooth_pair"),
    ("data tile dialogs (open, export, import)", "data_import"),
    ("IDE clone dialog", "git_clone"),
    ("store tile modals (install, remove, add a source)", "store_install"),
    ("disks tile modals (format, unlock)", "disks_format"),
    ("flows tile modals (run, import)", "flows_import"),
    ("chat consent popovers", "approvals_decide"),
];

#[test]
fn every_screen_of_the_list_has_a_chat_tool() {
    let tools = tool_names();
    let missing: Vec<String> = SCREEN_TOOLS.iter().filter(|(_, t)| !tools.contains(*t)).map(|(s, t)| format!("{s}: tool {t}")).collect();
    assert!(missing.is_empty(), "these screens have no chat tool (or lost it): {missing:?}");
}

//! What the client page tells the person about the device key is true in each place it runs: in a browser tab the browser keeps it; in the
//! window program (`iyakki-connect window`, which serves its own `keys.js`) the program keeps it. Source-level checks; the page itself ran in
//! headless Chrome in `window_browser.rs` (ignored by default).

const PAGE_JS: &str = include_str!("../src/clientpage/page.js");
const WINDOW_KEYS: &str = include_str!("../../iyakki-connect/web/window-keys.js");
const BROWSER_KEYS: &str = include_str!("../../iyakki-client-engine/js/keys.js");

#[test]
fn the_enrol_sentence_about_the_key_is_chosen_by_who_holds_the_key() {
    let at = PAGE_JS.find("$(\"keyinfo\").textContent =").expect("the enrol form sets the key sentence");
    let line = PAGE_JS[at..].lines().next().unwrap();
    assert!(line.contains("keys.heldByProgram ? keys.describeKey(null)"), "the program's own words come first: {line}");
    assert!(line.contains("the browser will keep it"), "the browser sentence stays for a browser tab: {line}");
    // the window program's keys.js says the program holds it and marks itself; the browser's keys.js does not
    assert!(WINDOW_KEYS.contains("export const heldByProgram = true;"));
    assert!(WINDOW_KEYS.contains("held by the iyakki-connect program on this computer, not by this page"));
    assert!(!BROWSER_KEYS.contains("heldByProgram"), "a browser tab must not claim the program holds the key");
}

#[test]
fn the_page_opens_an_apps_display_list_in_a_window_or_the_phone_form_only_when_the_machine_agreed() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    const CSS: &str = include_str!("../src/clientpage/page.css");
    assert!(PAGE_JS.contains("import(\"/connect/uidisplay.js\")"), "the page loads the one shared module");
    assert!(PAGE_JS.contains("mountDisplayList({ engine, canvas"), "the page mounts it with the engine and its own canvas");
    assert!(INDEX.contains("id=\"app\"") && INDEX.contains("id=\"app-aria\""), "a canvas and an accessibility host for the app");
    // the additive message pair: the page reaches it through the shared link, which makes the engine commands app_open, app_input and app_close
    assert!(PAGE_JS.contains("createAppLink({ engine, pump") && PAGE_JS.contains("appLink.openApp(id, plan.w, plan.h)"), "the Apps menu opens an app through the link");
    assert!(PAGE_JS.contains("case \"app\": if (files && files.onMessage(o.body)) break; if (clipsync && clipsync.onMessage(o.body)) break; if (watch && watch.onMessage(o.body)) break; if (mobile && mobile.onMessage(o.body)) break; if (appLink) appLink.onRecord(o)"), "the engine's app records reach the file transfer and the clipboard list first and then the link");
    // file transfer (F-CLIENT-01): its own module, loaded like the media half, with the page's controls; nothing is inline
    assert!(PAGE_JS.contains("import(\"/connect/files.js\")") && PAGE_JS.contains("files.onBinary(m.data)") && PAGE_JS.contains("if (files) files.reset();"));
    assert!(iyakki_remote::clientpage::PATHS.contains(&"/connect/files.js") && iyakki_remote::clientpage::serve("/connect/files.js").is_some());
    assert!(INDEX.contains("id=\"files-row\"") && INDEX.contains("id=\"files-pick\" type=\"file\""), "the file controls exist and stay hidden until the machine agreed");
    for cmd in ["app_open", "app_input", "app_close"] {
        assert!(iyakki_client_engine::UIDISPLAY_JS.contains(cmd), "the shared module makes {cmd}");
    }
    // the button exists only when the machine agreed to the capability; an older machine shows no Apps button and the page is as before
    assert!(PAGE_JS.contains("agreed.includes(\"display.list\")") && PAGE_JS.contains("$(\"apps\").hidden = !on"));
    assert!(INDEX.contains("id=\"apps\"") && INDEX.contains("id=\"apps\" type=\"button\" aria-label=\"Apps\" title=\"Apps\" hidden>"), "hidden until agreed");
    // the window and the phone form, a title bar with Close, the resize and the machine's screen behind
    assert!(PAGE_JS.contains("uiDisplay.panePlan(") && PAGE_JS.contains("appView.resize(plan.w, plan.h)"));
    assert!(INDEX.contains("id=\"app-title\"") && INDEX.contains("id=\"app-close\""));
    assert!(CSS.contains("#stage[data-appform=\"window\"]") && CSS.contains("#stage[data-appform=\"phone\"]"), "both forms have a style");
    // the content security policy still holds: no inline script or style was added for the app view
    assert!(!INDEX.contains("<script>") && INDEX.matches("style=\"").count() <= 1, "no inline script, and no inline style beyond the old noscript line");
    assert!(iyakki_remote::clientpage::PATHS.contains(&"/connect/uidisplay.js"));
    assert!(iyakki_remote::clientpage::serve("/connect/uidisplay.js").is_some(), "the module is served");
    let served = iyakki_remote::clientpage::serve("/connect/uidisplay.js").unwrap();
    assert!(String::from_utf8_lossy(&served.body).contains("export function panePlan"), "the served module has the window and phone plan");
}

#[test]
fn the_page_has_the_clipboard_list_as_its_own_module_off_until_the_machine_agreed_and_the_phone_app_can_open_it() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    assert!(PAGE_JS.contains("import(\"/connect/clipsync.js\")") && PAGE_JS.contains("if (clipsync) clipsync.reset();"));
    assert!(PAGE_JS.contains("clipsync.onMessage(o.body)") && PAGE_JS.contains("clipsync.setCaps(agreed)"), "the engine's records and the agreed capabilities reach it");
    assert!(iyakki_remote::clientpage::PATHS.contains(&"/connect/clipsync.js") && iyakki_remote::clientpage::serve("/connect/clipsync.js").is_some());
    assert!(INDEX.contains("id=\"clipsync-row\" hidden") && INDEX.contains("id=\"clipsync-sync\" type=\"checkbox\">"), "hidden until agreed; the switch is a checkbox that is not checked");
    assert!(!INDEX.contains("id=\"clipsync-sync\" type=\"checkbox\" checked"), "keep in sync is off by default");
    assert!(PAGE_JS.contains("panel=clip"), "the app's Clipboard tile opens the page at the list");
    assert!(iyakki_client_engine::MEDIA_JS.contains("\"clipboard.sync\""), "the Devices button shows when only the list is agreed");
}

// F-MOB-49: the Mobile view is its own module and its own WebAssembly file, both served by the machine; the page only wires them.
#[test]
fn the_page_has_the_mobile_view_as_its_own_module_only_when_the_machine_agreed_and_the_phone_app_can_ask_for_it() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    use iyakki_remote::clientpage::{serve, CSP, PATHS};
    // the module and the apps are files of the page, served with the page's own headers; nothing is inline
    assert!(PATHS.contains(&"/connect/mobileview.js") && PATHS.contains(&"/connect/mobile-apps.wasm"));
    let js = serve("/connect/mobileview.js").expect("the module is served");
    assert!(String::from_utf8_lossy(&js.body).contains("export function createMobileView"));
    let wasm = serve("/connect/mobile-apps.wasm").expect("the apps are served");
    assert_eq!(&wasm.body[..4], b"\0asm", "a WebAssembly module");
    assert!(wasm.body.len() < 1536 * 1024, "under the budget of 1.5 MB: {}", wasm.body.len());
    assert!(CSP.contains("script-src 'self' 'wasm-unsafe-eval'") && CSP.contains("connect-src 'self'"), "the page may run a module it was served and talk to nobody else");
    // the page loads the module, hands it the agreed capabilities and the engine's records, and forgets what waits when the session drops
    assert!(PAGE_JS.contains("import(\"/connect/mobileview.js\")") && PAGE_JS.contains("mobile.setCaps(agreed)") && PAGE_JS.contains("mobile.onMessage(o.body)") && PAGE_JS.contains("if (mobile) mobile.reset();"));
    assert!(PAGE_JS.contains("fetch(\"/connect/mobile-apps.wasm\""), "the apps come from the machine that served the page");
    // only on a machine that agreed to port calls; an older machine shows no button and says so when the phone asked for the view
    assert!(PAGE_JS.contains("agreed.includes(\"port.calls\")") && PAGE_JS.contains("$(\"mobile-view\").hidden = !mobileOffered()"));
    assert!(INDEX.contains("id=\"mobile-view\" type=\"button\"") && INDEX.contains("title=\"Mobile view\" hidden>"), "hidden until agreed");
    assert!(PAGE_JS.contains("view=mobile") && PAGE_JS.contains("does not offer the Mobile view"), "the phone app asks with ?view=mobile; a machine without it is said so");
    // the switch: Home on the view's bar and the button go to the Remote screen and back; a workspace is opened on the Remote screen
    assert!(PAGE_JS.contains("key.startsWith(\"remote:\")") && PAGE_JS.contains("if (mobileOn) hideApp(); else openMobile();"));
    assert!(PAGE_JS.contains("Opening a workspace is done on the Remote screen"));
    // the call lines go as the additive message, made by the module, never by hand here; nothing of a call is logged
    assert!(iyakki_client_engine::MOBILEVIEW_JS.contains("t: \"port_call\"") && !iyakki_client_engine::MOBILEVIEW_JS.contains("console."));
    assert!(!PAGE_JS.contains("port_call"), "the page itself makes no call");
    // F-MOB-181, F-MOB-188 (EXPERIMENTAL): the phone's tiles are asked for with ?tiles=1 only, handed to the module as a flag, and the module opens on them
    // only when told; the page never turns them on by itself
    assert!(PAGE_JS.contains("[?&]tiles=1(&|$)") && PAGE_JS.contains("tiles: mobileTiles"), "the tiles come only from the phone app's query");
    assert!(iyakki_client_engine::MOBILEVIEW_JS.contains("tiles = false") && iyakki_client_engine::MOBILEVIEW_JS.contains("\"tiles\""), "off unless asked");
    assert!(!INDEX.contains("<script>"), "no inline script was added");
}

// F-MOB-122: the background watcher is its own module, served with the page; the page wires it only when the app's service hands it `IyakkiWatch`
// and asked with ?watch=1, never asks for a password in that mode, and keeps the picture quiet.
#[test]
fn the_page_has_the_background_watcher_as_its_own_module_used_only_with_the_apps_bridge_and_never_asking_for_a_password() {
    use iyakki_remote::clientpage::{serve, PATHS};
    assert!(PATHS.contains(&"/connect/watch.js"));
    let js = serve("/connect/watch.js").expect("served");
    let text = String::from_utf8_lossy(&js.body).to_string();
    assert!(text.contains("export function createWatch") && !text.contains("console.") && !text.contains("agents.answer"), "an approval is never made here");
    assert!(PAGE_JS.contains("watch=1(&|$)") && PAGE_JS.contains("typeof window.IyakkiWatch === \"object\""), "only with the bridge");
    assert!(PAGE_JS.contains("watch.signInNeeded()") && PAGE_JS.contains("watch.onLive()") && PAGE_JS.contains("watch.onMessage(o.body)"));
    assert!(PAGE_JS.contains("a hidden page never asks for a password"));
    assert!(!PAGE_JS.contains("port_call"), "the page itself makes no call");
    // the live view of the Mobile view asks for the push too
    assert!(PAGE_JS.contains("mobile.watch(true)"));
}

#[test]
fn the_menu_bar_is_one_compact_bar_above_the_picture_and_full_screen_hides_it_behind_a_tab() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    const CSS: &str = include_str!("../src/clientpage/page.css");
    // every button keeps its id and its name, the badge comes first
    let bar = &INDEX[INDEX.find("<div id=\"bar\"").expect("the bar")..INDEX.find("id=\"shared\"").unwrap()];
    assert!(bar.find("EXPERIMENTAL").unwrap() < bar.find("id=\"apps\"").unwrap(), "the badge is first");
    for id in ["apps", "mobile-view", "devices", "kbd", "fit", "full", "bye"] {
        assert!(bar.contains(&format!("id=\"{id}\"")), "button {id} stays in the bar");
    }
    for label in [">Apps<", ">Mobile view<", ">Devices<", ">Keyboard<", ">Fill height<", ">Full screen<", ">Disconnect<"] {
        assert!(bar.contains(label), "label {label} as before");
    }
    // icon buttons: each has an in-house inline SVG, the old label as its accessible name and tooltip, and the text only on wide windows
    for (id, label) in [("apps", "Apps"), ("mobile-view", "Mobile view"), ("devices", "Devices"), ("kbd", "Keyboard"), ("fit", "Fill height"), ("full", "Full screen"), ("bye", "Disconnect")] {
        let b = &bar[bar.find(&format!("id=\"{id}\"")).unwrap()..];
        let b = &b[..b.find("</button>").unwrap()];
        assert!(b.contains(&format!("aria-label=\"{label}\"")) && b.contains(&format!("title=\"{label}\"")), "{id}: name and tooltip {label}");
        assert!(b.contains("<svg") && b.contains("<use href=\"#i-"), "{id}: an icon");
        assert!(b.contains(&format!("<span class=\"lbl\">{label}</span>")), "{id}: the label for wide windows");
    }
    assert!(INDEX.contains("<symbol id=\"i-apps\"") && !INDEX.contains("<img") && !CSS.contains("@font-face"), "icons are inline SVG symbols, no font, no file");
    assert!(CSS.contains("@media (min-width: 900px)") && CSS.contains("#bar .lbl"), "text next to the icon on a wide window");
    assert!(CSS.contains("#bar button:focus-visible") && CSS.contains("#bar button[aria-pressed=\"true\"]"), "focus ring and the pressed state");
    assert!(PAGE_JS.contains("aria-pressed") && PAGE_JS.contains("setBarLabel"), "toggles show active, relabelled buttons keep their name");
    assert!(INDEX.contains("id=\"bar-tab\"") && INDEX.contains("aria-label=\"Show the menu\" hidden"), "the tab that brings the bar back");
    // pinned at the top across the page, 40 px buttons, wraps, capped so it never fills the page
    let rule = &CSS[CSS.find("#bar {").unwrap()..];
    let rule = &rule[..rule.find('\n').unwrap()];
    assert!(rule.contains("position: absolute") && rule.contains("top: 0") && rule.contains("left: 0; right: 0") && rule.contains("flex-wrap: wrap") && rule.contains("max-height: 45vh"), "{rule}");
    assert!(CSS.contains("#bar button { min-height: 44px; min-width: clamp(44px"), "44 px icon buttons");
    // the picture is laid out under the bar by the tested function, and Full screen hides the bar
    assert!(PAGE_JS.contains("pictureLayout({ vw: window.innerWidth, vh: window.innerHeight, barH: bh"));
    assert!(PAGE_JS.contains("setBarHidden(true)") && PAGE_JS.contains("$(\"bar-tab\").addEventListener(\"click\""));
    assert!(iyakki_client_engine::GLUE_JS.contains("export function pictureLayout"), "the arithmetic is served with the engine");
}

// D-CONN-1: "Keep this device signed in" is an opt-in box that is OFF, a module the machine serves, and a ticket kept beside the device key; the password never.
#[test]
fn the_sign_in_form_has_an_unticked_keep_this_device_signed_in_box_that_never_keeps_the_password_and_the_page_shows_a_kept_ticket_instead_of_asking() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    use iyakki_remote::clientpage::{serve, PATHS};
    assert!(PATHS.contains(&"/connect/resume.js") && serve("/connect/resume.js").is_some());
    assert!(String::from_utf8_lossy(&serve("/connect/resume.js").unwrap().body).contains("export function createResume"));
    // the box: not checked, hidden until the host can keep a ticket, with the plain explanation
    assert!(INDEX.contains("id=\"keep-device\" type=\"checkbox\">") && !INDEX.contains("id=\"keep-device\" type=\"checkbox\" checked"), "off by default");
    assert!(INDEX.contains("id=\"keep-device-row\" hidden"), "hidden until the module says this host can keep a ticket");
    for words in ["a key kept on this device only, never your password", "remove it any time in Settings, Remote access, Devices", "up to 14 days"] {
        assert!(INDEX.contains(words), "{words}");
    }
    // the old in-memory box still exists and is only used when the new one is not ticked
    assert!(PAGE_JS.contains("creds = !keepDevice && $(\"keep\").checked ? { user, password } : null;"));
    // the ticket is shown at the sign-in step, before the form and before any kept password
    let at = PAGE_JS.find("resume.trySignIn()").expect("the sign-in step tries the ticket");
    assert!(at < PAGE_JS[at..].find("if (creds)").map_or(usize::MAX, |i| at + i), "before the password kept in memory");
    // the computer's ticket messages are taken before the engine sees them, and a new socket may show the ticket once
    assert!(PAGE_JS.contains("if (resume && resume.onText(m.data)) return; engine.onText(m.data);") && PAGE_JS.contains("if (resume) resume.reset();"));
    // Disconnect and a removal or sign-out on the computer end it here too
    assert!(PAGE_JS.contains("if (resume) resume.signOut();") && PAGE_JS.contains("resume.ended()"));
    // after a password sign-in the box decides: ask to be kept, or end what was kept
    assert!(PAGE_JS.contains("pendingKeep = resume && resume.available() ? keepDevice : null;") && PAGE_JS.contains("resume.afterPassword(keep)"));
    // the person is told in words when a session opened without the password cannot open the vault
    assert!(PAGE_JS.contains("m.VAULT_LOCKED") && INDEX.contains("id=\"resumed\""));
    // the window program keeps nothing in the browser: its keys module has no ticket functions, so the box stays hidden there
    assert!(!WINDOW_KEYS.contains("saveTicket") && !WINDOW_KEYS.contains("loadTicket"));
    assert!(BROWSER_KEYS.contains("export async function saveTicket") && BROWSER_KEYS.contains("export async function forgetTicket"));
    // the ticket is never put in an address
    assert!(!PAGE_JS.contains("location.hash = ") && !iyakki_client_engine::RESUME_JS.contains("location"));
}

// KI-5480: the page draws only the rectangle the engine says changed, and pinches about the fingers
#[test]
fn the_page_copies_only_the_changed_rectangle_and_pinches_about_the_fingers() {
    assert!(PAGE_JS.contains("dirty = unionRect(dirty,") && PAGE_JS.contains("ctx.putImageData(img, 0, 0, r.x, r.y, r.w, r.h)"), "a frame record's rectangle is joined and drawn alone");
    assert!(PAGE_JS.contains("r = null; }") && PAGE_JS.contains("if (force) { lastVersion = -1; dirty = null; }"), "a size change or a forced draw copies the whole picture");
    assert!(PAGE_JS.contains("zoomAt(shown, m.x, m.y,"), "the pinch zooms about the fingers");
    assert!(PAGE_JS.contains("fitMode === \"fill\" ? \"actual\" : \"whole\"") || PAGE_JS.contains("fitMode === \"fill\" ? \"actual\""), "the Fit button has a 100 percent step");
}

// Owner report 2026-12-07 (OWNER-BUGS 17 and 18, KI-5953): the vault chip is a tap target that opens one small prompt; the Mobile view card is one short line.
#[test]
fn the_vault_chip_opens_a_small_unlock_prompt_and_the_mobile_view_card_has_one_line_and_the_how_to_only_as_a_tooltip() {
    const INDEX: &str = include_str!("../src/clientpage/index.html");
    assert!(INDEX.contains("<button id=\"resumed\"") && INDEX.contains("id=\"vault-prompt\"") && INDEX.contains("id=\"vault-pass\" type=\"password\""), "chip button and prompt with a password field");
    assert!(INDEX.contains(">Unlock</button>") && INDEX.contains(">Cancel</button>"));
    assert!(PAGE_JS.contains("resume.unlock($(\"vault-pass\").value)") && PAGE_JS.contains("onUnlocked") && PAGE_JS.contains("onUnlockRefused"));
    // the typed value is cleared after the send and never put in a toast, a title or a log line
    assert!(PAGE_JS.contains("$(\"vault-pass\").value = \"\""));
    // the card: the how-to is the tooltip of the text, not a paragraph
    assert!(PAGE_JS.contains("$(\"mobile-off-text\").title = o.how"));
}

/// F-MOB-43: the Mobile view's page gives the phone form the whole page (`bare`), and only the Mobile view does: the machine's own apps keep the
/// title bar. (Pinned 2026-12-10: the wiring came with F-MOB-49; this test fails if either side is lost.)
#[test]
fn only_the_mobile_view_asks_for_the_bare_phone_pane() {
    assert!(PAGE_JS.contains("const mobilePlan = () => uiDisplay.panePlan({") && PAGE_JS.contains("bare: true });"), "the Mobile view's plan is bare");
    assert!(PAGE_JS.contains("const plan = mobileOn ? mobilePlan() : planNow();"), "the layout chooses it for the Mobile view only");
    let plain: Vec<&str> = PAGE_JS.lines().filter(|l| l.contains("const planNow =")).collect();
    assert_eq!(plain.len(), 1);
    assert!(!plain[0].contains("bare"), "the machine's own apps keep their title bar: {}", plain[0]);
    assert_eq!(PAGE_JS.matches("bare: true").count(), 1, "one place asks for the whole page");
}

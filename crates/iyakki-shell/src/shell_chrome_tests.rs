//! The Material family reaches the shell's own chrome and its pixel-toolkit dialogs (F-SDK-815, F-SDK-816): the real shell is drawn at the sign-in
//! screen and at Home in every flavour, the pixels are read where the bar, the dock plate, the Home plate, a consent dialog and an approval card sit,
//! and with no flavour chosen the same screens keep the old look. `IYAKKI_SHOTS_DIR=<folder>` also writes each picture as `chrome-<flavour>-<screen>.png`.
use super::tests::*;
use super::*;
use iyakki_uikit::skins::MATERIAL_FLAVOURS;
use iyakki_uikit::theme::Theme;

const W: u32 = 1280;
const H: u32 = 800;

fn flavour(key: &str) -> iyakki_uikit::look::Look {
    iyakki_uikit::skins::shipped().into_iter().find(|(k, _)| k == key).unwrap().1.unwrap().look
}

/// The shell takes the Look the way its heartbeat does: the Look, the flavour colours over the theme, the active Look for the toolkit.
fn take(sh: &mut Shell, key: Option<&str>) -> Theme {
    let look = key.map(flavour).unwrap_or_default();
    sh.look = look.clone();
    match look_impl::custom_colours(&look) {
        Some(t) => iyakki_uikit::theme::set_custom(Some(t)),
        None => iyakki_uikit::theme::set_custom(None),
    }
    iyakki_uikit::look_registry::set_active(&look);
    *iyakki_uikit::theme::current()
}

/// Put the thread's theme and Look back.
struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        iyakki_uikit::theme::set_custom(None);
        iyakki_uikit::theme::set_current(iyakki_uikit::theme::ThemeId::Dark);
        iyakki_uikit::look_registry::set_active(&iyakki_uikit::look::Look::default());
    }
}

fn px(g: &Gfx, x: f32, y: f32) -> [u8; 4] {
    let i = ((y as u32 * g.width() + x as u32) * 4) as usize;
    let d = g.rgba();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= 2)
}

/// The dock plate is the card container under a faint light layer of the wallpaper's frost: within a few steps of it.
fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= 8)
}

fn shot(g: &Gfx, flavour: &str, screen: &str) {
    if let Ok(dir) = std::env::var("IYAKKI_SHOTS_DIR") {
        let _ = std::fs::create_dir_all(&dir);
        g.save_png(&std::path::Path::new(&dir).join(format!("chrome-{flavour}-{screen}.png"))).unwrap();
    }
}

fn home(tag: &str, key: Option<&str>) -> (Shell, Gfx, Theme) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    if let Some(k) = key {
        // the person's choice is saved the way the Look page saves it; the shell reads it at its next heartbeat
        iyakki_uikit::look_registry::choose(&sh.env.data_dir().to_path_buf(), "root", k).unwrap_or_else(|p| panic!("{k}: {p:?}"));
        iyakki_uikit::look_registry::notify_changed();
    }
    sh.resize_for_test(W, H);
    for _ in 0..60 {
        sh.handle(&Event::Tick);
    }
    let mut g = Gfx::new(W, H);
    sh.render(&mut g);
    (sh, g, *iyakki_uikit::theme::current())
}

fn confirm_over(g: &mut Gfx) {
    iyakki_uikit::widgets::render_confirm(g, R::new(0.0, 0.0, W as f32, H as f32), 1.0, "Delete this file?", "Delete");
}

#[test]
fn home_in_every_flavour_has_the_material_bar_dock_and_plate() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (sh, g, t) = home(&format!("chrome-home-{k}"), Some(k));
        shot(&g, k, "home");
        let (plate, _) = sh.dock_layout(W, H, scale_for(W, H)).expect("a dock");
        assert!(near(px(&g, plate.x + plate.w / 2.0, plate.y + 5.0), t.card), "{k}: the dock plate is the card container, got {:?}", px(&g, plate.x + plate.w / 2.0, plate.y + 5.0));
        let isl = launcher::island_rect(W, H, scale_for(W, H), 6);
        let at = px(&g, isl.x + isl.w / 2.0, isl.y + 14.0);
        assert!(close(at, t.card), "{k}: the Home plate is the card container, got {at:?} want {:?}", t.card);
    }
}

#[test]
fn the_top_bar_of_an_open_app_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (mut sh, mut g, t) = home(&format!("chrome-bar-{k}"), Some(k));
        sh.open_for_test(PApp::Settings);
        sh.render(&mut g);
        shot(&g, k, "topbar");
        assert!(close(px(&g, 400.0, 10.0), t.panel), "{k}: the top bar is the panel container, got {:?} want {:?}", px(&g, 400.0, 10.0), t.panel);
        assert!(!close(px(&g, 400.0, 47.0), t.panel), "{k}: the rule closes the bar");
    }
}

#[test]
fn the_classic_home_keeps_its_old_look_when_no_flavour_is_chosen() {
    let _r = Reset;
    let (_, g, t) = home("chrome-home-classic", None);
    assert!(!iyakki_uikit::chrome::on());
    // the old bar is see-through over the wallpaper and has its bevel in the last row: neither is the Material panel or rule
    assert_ne!(px(&g, 400.0, 47.0), t.border);
}

#[test]
fn a_consent_dialog_over_home_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (_, mut g, t) = home(&format!("chrome-consent-{k}"), Some(k));
        let before = px(&g, 5.0, 400.0);
        confirm_over(&mut g);
        shot(&g, k, "consent");
        let after = px(&g, 5.0, 400.0);
        assert!(after[0] <= before[0] && after[1] <= before[1] && after != before, "{k}: a scrim dims the page, {before:?} -> {after:?}");
        let p = R::new((W as f32 - 540.0) / 2.0, (H as f32 - 170.0) / 2.0, 540.0, 170.0);
        assert!(close(px(&g, p.x + 10.0, p.y + p.h / 2.0), t.card), "{k}: the dialog is the card container");
    }
}

#[test]
fn an_approval_card_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (_, mut g, t) = home(&format!("chrome-approval-{k}"), Some(k));
        let mut ask = crate::devask::DevAsk::default();
        ask.pending = Some(iyakki_shared::devmode::grants::ShellRequest { kind: "shell".into(), computer: "laptop".into(), account: "root".into(), as_root: false, minutes: 10, why: "check the logs".into(), at: 1 });
        ask.open = true;
        crate::devask::render(&mut ask, &mut g, W, H, 1.0, 0);
        shot(&g, k, "approval");
        let c = ask.rect.expect("the card was drawn");
        assert!(close(px(&g, c.x + 8.0, c.y + c.h / 2.0), t.card), "{k}: the approval card is the card container, got {:?}", px(&g, c.x + 8.0, c.y + c.h / 2.0));
    }
}

#[test]
fn the_sign_in_screen_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (mut sh, _) = shell_with_users(&format!("chrome-login-{k}"));
        let t = take(&mut sh, Some(k));
        sh.resize_for_test(W, H);
        for _ in 0..40 {
            sh.handle(&Event::Tick);
        }
        let mut g = Gfx::new(W, H);
        sh.render(&mut g);
        shot(&g, k, "signin");
        assert!(matches!(sh.screen, Screen::Login(_)), "the sign-in screen");
        assert!(close(px(&g, 400.0, 10.0), t.panel), "{k}: the sign-in bar is the panel container, got {:?}", px(&g, 400.0, 10.0));
    }
}

#[test]
fn the_signout_prompt_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (mut sh, mut g, t) = home(&format!("chrome-signout-{k}"), Some(k));
        sh.signout.card = true;
        sh.render(&mut g);
        shot(&g, k, "signout");
        assert!(close(px(&g, 800.0, 440.0), t.card), "{k}: the prompt is the card container, got {:?}", px(&g, 800.0, 440.0));
    }
}

// F-SDK-3901 (2026-12-03, lane V): the lock screen drawn in every flavour. The shell is signed in, locked the way the idle timer locks it, drawn, and the card
// of the lock prompt is read where it sits (the same card as the sign-in screen: the container colour of the flavour). To remove: this test.
#[test]
fn the_lock_screen_is_material_in_every_flavour() {
    let _r = Reset;
    for k in MATERIAL_FLAVOURS {
        let (mut sh, _, t) = home(&format!("chrome-lock-{k}"), Some(k));
        assert!(sh.lock_screen("the test"), "{k}: the signed-in shell locks");
        assert!(sh.is_locked());
        for _ in 0..10 {
            sh.handle(&Event::Tick);
        }
        let mut g = Gfx::new(W, H);
        sh.render(&mut g);
        shot(&g, k, "lock");
        let c = auth_card(W, H, scale_for(W, H), 1);
        let at = px(&g, c.x + 6.0, c.y + c.h / 2.0);
        assert!(near(at, t.card), "{k}: the lock card is the card container, got {at:?} want {:?}", t.card);
        // nothing of the desktop stays under the prompt: no top bar at the top edge
        assert!(!close(px(&g, 400.0, 10.0), t.panel), "{k}: no top bar over the lock screen");
    }
}

// F-SDK-3900 (lane M1, 2026-12-02): the shell reads the person's skin file the way it reads the Look: at sign-in and when Settings or the assistant says the
// Look changed. A good file is in force with its colours (the sheet's theme block is the custom theme), a file that went bad is said in the access log and
// changes nothing, and taking the file away puts the person's chosen theme back. Written together with the call in `apply_look_colours`.
// To remove: this test.
#[test]
fn the_shell_reads_the_skin_file_at_sign_in_and_when_the_look_changes_and_says_a_bad_one() {
    let _r = Reset;
    let (mut sh, _, _) = home("skinfile-start", None);
    let dir = sh.env.data_dir().to_path_buf();
    let file = dir.join("themes/root/skin-root.css");
    assert!(crate::skin_start::status().contains("no skin file"), "none kept: the Look draws alone, got {}", crate::skin_start::status());
    assert!(!iyakki_uikit::theme::is_custom());
    // a good text with a theme block: kept and read at the next heartbeat after the Look is said to have changed
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "theme { name: Dusk; base: dark; bg-top: #17112b; bg-bottom: #100b22; card: #231a42; card-hover: #2d2254; card-sel: #382b68;\n  border: #54469a; accent: #b79cff; panel: #1e1738; field: #1a1433; well: #150f2b; button: #281e4b; button-hot: #382b68; }\nskin { base: futuristic; }\n").unwrap();
    iyakki_uikit::look_registry::notify_changed();
    for _ in 0..3 {
        sh.handle(&Event::Tick);
    }
    assert!(crate::skin_start::status().contains("in use"), "{}", crate::skin_start::status());
    assert!(iyakki_uikit::theme::is_custom(), "the sheet's colours are the theme in force");
    assert_eq!(iyakki_uikit::theme::current().accent, [0xb7, 0x9c, 0xff, 255]);
    // a file that went bad on disk: said once in the access log with its line, and the Look alone draws
    std::fs::write(&file, "skin { glow: banana; }").unwrap();
    iyakki_uikit::look_registry::notify_changed();
    for _ in 0..3 {
        sh.handle(&Event::Tick);
    }
    assert!(crate::skin_start::status().contains("refused") && crate::skin_start::status().contains("line 1"), "{}", crate::skin_start::status());
    assert!(!iyakki_uikit::theme::is_custom(), "a refused file leaves no colours of its own");
    // taken away: no file again
    std::fs::remove_file(&file).unwrap();
    iyakki_uikit::look_registry::notify_changed();
    for _ in 0..3 {
        sh.handle(&Event::Tick);
    }
    assert!(crate::skin_start::status().contains("no skin file"));
}

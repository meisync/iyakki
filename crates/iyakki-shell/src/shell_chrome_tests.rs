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

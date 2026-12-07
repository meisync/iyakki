//! Pictures of every Settings page through the pixel canvas, to be looked at by eye (lane set-a, 2026-12-06). Written only when the environment names a folder
//! (`IYAKKI_SETTINGS_SHOTS=/an/existing/folder cargo test -p iyakki-app-settings settings_pictures`): every page at 1280x720 and at 360x740, text 1x, one PNG
//! each, and an `index.html` contact sheet with the page's title under each picture. Without the variable the test does nothing, so a normal run writes no files.

use super::tests_sweep::{all_panels, page};
use iyakki_ui_sdk::raster::save_list_png;

#[test]
fn settings_pictures() {
    // the folder comes from the environment, or from /tmp/settings-shots.want (a build pod cannot take the variable): its first line is the folder
    let dir = match std::env::var("IYAKKI_SETTINGS_SHOTS") {
        Ok(d) => d,
        Err(_) => match std::fs::read_to_string("/tmp/settings-shots.want") {
            Ok(d) => d.trim().to_string(),
            Err(_) => return,
        },
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("the folder");
    let th = iyakki_ui_sdk::look::Look::default().theme;
    let mut cells = String::new();
    for i in 0..all_panels().len() {
        let mut row = String::new();
        let mut title = String::new();
        let mut id = String::new();
        for (w, h, tag) in [(1280u32, 720u32, "desk"), (360, 740, "phone")] {
            let mut host = page(i, (w, h), 1.0);
            id = host.app.0.id().to_string();
            title = host.app.0.title();
            let list = host.record();
            let name = format!("{id}-{tag}.png");
            save_list_png(&list, th.bg_top, &dir.join(&name)).expect("a picture is written");
            row += &format!("<a href=\"{name}\"><img src=\"{name}\" loading=\"lazy\" alt=\"{title} {tag}\"></a>");
        }
        cells += &format!("<section><h2>{title} <small>{id}</small></h2><div class=\"pair\">{row}</div></section>\n");
    }
    let html = format!("<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Settings pages</title><style>body{{font:15px system-ui;margin:16px;background:#15171c;color:#e8e8ec}}h1{{font-size:20px}}h2{{font-size:16px;margin:24px 0 8px}}small{{color:#9aa}}.pair{{display:flex;gap:12px;align-items:flex-start;flex-wrap:wrap}}img{{border:1px solid #333;border-radius:6px;max-width:100%;background:#000}}.pair a:first-child img{{width:640px}}.pair a:last-child img{{width:180px}}</style><h1>Every Settings page, 1280x720 and 360x740, text 1x (drawn through the pixel canvas)</h1>\n{cells}");
    std::fs::write(dir.join("index.html"), html).expect("the contact sheet");
}

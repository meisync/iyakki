//! Pictures of the shared widgets through the pixel canvas, to be looked at by eye. They are written only when the environment names a folder
//! (`IYAKKI_WIDGET_PICS=/an/existing/folder cargo test -p iyakki-ui-sdk widget_pictures`); without it the test does nothing, so a normal run writes no files.

use crate::canvas::{Canvas, TextStyle};
use crate::cards::*;
use crate::event::UiKey;
use crate::formrows::{FormRow, FormRows};
use crate::geom::Rect;
use crate::icons::NAMES;
use crate::look::Look;
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::raster::RasterCanvas;
use crate::size::{Metrics, TypeRole};
use crate::tabs::TabStrip;
use crate::theme::Theme;
use crate::widgets::series_color;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

fn shot(dir: &std::path::Path, name: &str, w: f32, h: f32, touch: bool, scale: f32, f: &mut dyn FnMut(&mut dyn Canvas, &Theme, &Metrics, Rect)) {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut g = Gfx::new(w as u32, h as u32);
    g.clear(th.bg_top);
    {
        let mut c = RasterCanvas::new(&mut g, R { x: 0.0, y: 0.0, w, h }, 1.0);
        f(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    }
    g.save_png(&dir.join(name)).expect("a picture is written");
}

fn rows() -> FormRows {
    let mut f = FormRows::new(500);
    f.set_rows(vec![
        FormRow::switch("wifi", "Wi-Fi", true).with_help("Join networks nearby"),
        FormRow::check("auto", "Update on its own", false),
        FormRow::radio("mode", "Power mode", &["Saver", "Balanced", "Fast"], 1).with_help("Balanced is a good start"),
        FormRow::slider("vol", "Volume", 0.0, 100.0, 5.0, 40.0).with_unit("%"),
        FormRow::stepper("sleep", "Sleep after", 1, 30, 5, 10).with_unit("min").with_error("Longer than the battery lasts"),
        FormRow::switch("bt", "Bluetooth", false).disabled(),
    ]);
    f.key(UiKey::Down);
    f.key(UiKey::Down);
    f
}

fn modal_form() -> ModalForm {
    let mut f = ModalForm::new(700, "Add a provider")
        .with_note("Get a key from the provider's site and paste it here. It is kept in your vault and the assistant never sees it.")
        .text("Name", "work", "lowercase letters and digits")
        .choice("Kind", &["Ollama", "OpenAI", "Anthropic"], 1, "Left and Right change it")
        .secret("API key", "typed here, stored in your vault")
        .path("Certificate folder", "/etc/certs", "a folder on this computer")
        .number("Timeout", "30", Some(1.0), Some(600.0), "seconds");
    f.set_focus(2);
    f.text_in("sk-not-a-real-key-1234");
    f.set_error(Some("The provider did not answer in time."));
    f
}

fn cards_page(c: &mut dyn Canvas, th: &Theme, m: &Metrics, r: Rect) {
    let g = m.gutter();
    let area = Rect::new(r.x + g, r.y + g, r.w - 2.0 * g, r.h - 2.0 * g);
    let mut y = area.y;
    y += section_title(c, th, m, Rect::new(area.x, y, area.w, 100.0), "Overview") + g;
    let stats = [
        Stat { label: "Memory", value: "6.2 GB", detail: "of 16 GB in use", tone: Tone::Neutral, action: None },
        Stat { label: "Disk", value: "91 %", detail: "almost full", tone: Tone::Warn, action: Some(40) },
        Stat { label: "Updates", value: "3", detail: "ready to install", tone: Tone::Accent, action: None },
        Stat { label: "Battery", value: "100 %", detail: "charging", tone: Tone::Ok, action: None },
    ];
    y += stat_grid(c, th, m, Rect::new(area.x, y, area.w, 260.0), &stats) + g;
    y += progress_bar(c, th, m, Rect::new(area.x, y, area.w, 60.0), "Storage used by backups", 0.62, "62 %", Tone::Neutral).h + g;
    y += progress_bar(c, th, m, Rect::new(area.x, y, area.w, 60.0), "Disk", 0.91, "91 %", Tone::Err).h + g;
    let labels = ["claude-sonnet", "gpt-4o", "llama3.2:3b", "mistral"];
    let colors: Vec<_> = (0..labels.len()).map(|i| series_color(th, i)).collect();
    y += legend(c, th, m, Rect::new(area.x, y, area.w, 80.0), &labels, &colors) + g;
    let mut x = area.x;
    for (t, tone) in [("Online", Tone::Ok), ("Update ready", Tone::Accent), ("Low battery", Tone::Warn), ("Failed", Tone::Err), ("Neutral", Tone::Neutral)] {
        x = badge(c, th, m, (x, y), area.right() - x, t, tone).right() + m.gap(crate::tokens::Space::Md);
    }
    y += m.size(TypeRole::Small) * 2.0 + g;
    let a = chip(c, th, m, (area.x, y), area.w, "Today", true, 1);
    chip(c, th, m, (a.right() + 8.0, y), area.right() - a.right() - 8.0, "This week", false, 2);
    y += a.h + g;
    if r.bottom() - y > 160.0 {
        empty_state_icon(c, th, m, Rect::new(area.x, y, area.w, r.bottom() - y - g), "disks", "No backups yet", "Back up your files to keep them safe.", Some(("Back up now", 9)));
    }
}

#[test]
fn pictures_of_the_shared_widgets_are_written_when_a_folder_is_named() {
    let Some(dir) = std::env::var_os("IYAKKI_WIDGET_PICS").map(std::path::PathBuf::from) else {
        eprintln!("SKIP: IYAKKI_WIDGET_PICS is not set, no pictures written");
        return;
    };
    // the icon sheet: every name under its icon
    shot(&dir, "icons.png", 760.0, 560.0, false, 1.0, &mut |c, th, m, r| {
        for (i, n) in NAMES.iter().enumerate() {
            let (col, row) = ((i % 8) as f32, (i / 8) as f32);
            let cell = Rect::new(r.x + 12.0 + col * 92.0, r.y + 12.0 + row * 80.0, 88.0, 76.0);
            c.icon(n, Rect::new(cell.x + 20.0, cell.y, 48.0, 48.0), th.text);
            let w = c.measure(m.size(TypeRole::Caption), n, TextStyle::Regular);
            c.text(cell.x + (cell.w - w) / 2.0, cell.y + 54.0, m.size(TypeRole::Caption), th.muted, n, TextStyle::Regular);
        }
    });
    shot(&dir, "icons-small.png", 330.0, 70.0, false, 1.0, &mut |c, th, _, r| {
        for (i, n) in ["chat", "settings", "lock", "bell", "home", "search", "close", "volume-2"].iter().enumerate() {
            c.icon(n, Rect::new(r.x + 8.0 + i as f32 * 40.0, r.y + 8.0, 24.0, 24.0), th.text);
            c.icon(n, Rect::new(r.x + 8.0 + i as f32 * 40.0, r.y + 44.0, 16.0, 16.0), th.accent);
        }
    });
    let mut f = rows();
    shot(&dir, "formrows-wide.png", 1000.0, 520.0, false, 1.0, &mut |c, th, m, r| {
        f.draw(c, th, m, r.inset(m.gutter()));
    });
    let mut f = rows();
    shot(&dir, "formrows-phone.png", 360.0, 740.0, true, 1.0, &mut |c, th, m, r| {
        f.draw(c, th, m, r.inset(m.gutter()));
    });
    let mut f = rows();
    shot(&dir, "formrows-phone-3x.png", 360.0, 740.0, true, 3.0, &mut |c, th, m, r| {
        f.draw(c, th, m, r.inset(m.gutter()));
    });
    let dlg = Dialog::confirm(900, "Delete the backup of last night?", "This removes the copy from this computer. It cannot be undone.", "Delete", true);
    shot(&dir, "dialog.png", 800.0, 480.0, false, 1.0, &mut |c, th, m, r| {
        cards_page(c, th, m, r);
        dlg.draw(c, th, m, r);
    });
    shot(&dir, "dialog-phone-3x.png", 320.0, 480.0, true, 3.0, &mut |c, th, m, r| dlg.draw(c, th, m, r));
    let mf = modal_form();
    shot(&dir, "modalform.png", 800.0, 640.0, false, 1.0, &mut |c, th, m, r| mf.draw(c, th, m, r));
    shot(&dir, "modalform-phone.png", 360.0, 740.0, true, 1.0, &mut |c, th, m, r| mf.draw(c, th, m, r));
    shot(&dir, "modalform-tiny-3x.png", 320.0, 480.0, true, 3.0, &mut |c, th, m, r| mf.draw(c, th, m, r));
    let mut t = TabStrip::tabs(300, &["Overview", "Network", "Sound", "Privacy and security"]);
    t.set_selected(1);
    let mut s = TabStrip::segmented(320, &["Day", "Week", "Month"]);
    s.set_selected(2);
    shot(&dir, "tabs.png", 640.0, 220.0, false, 1.0, &mut |c, th, m, r| {
        let a = r.inset(m.gutter());
        let h = t.draw(c, th, m, a);
        s.draw(c, th, m, Rect::new(a.x, a.y + h + 20.0, 360.0, 100.0));
    });
    shot(&dir, "tabs-phone.png", 320.0, 220.0, true, 1.0, &mut |c, th, m, r| {
        let a = r.inset(m.gutter());
        let h = t.draw(c, th, m, a);
        s.draw(c, th, m, Rect::new(a.x, a.y + h + 12.0, a.w, 100.0));
    });
    shot(&dir, "cards.png", 1000.0, 860.0, false, 1.0, &mut |c, th, m, r| cards_page(c, th, m, r));
    shot(&dir, "cards-phone.png", 360.0, 900.0, true, 1.0, &mut |c, th, m, r| cards_page(c, th, m, r));
}

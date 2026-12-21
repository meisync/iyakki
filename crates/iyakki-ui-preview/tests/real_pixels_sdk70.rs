//! Test 70, lane sdk-amd (2026-12-19), F-SDK-149, F-SDK-327, F-SDK-7803 and F-SDK-942: four SDK views drawn into REAL PIXELS by the product's own pixel canvas
//! (`RasterCanvas` into `Gfx`, the program that draws the screen), and the pixels are read back: the picture of the media view is the picture's colour at its
//! centre and the bars at the sides are not; the spinner and the sliding bar change pixels with the clock and stay inside their own box and stand still under
//! reduced motion; a table that scrolls sideways paints other pixels after the scroll; the list of cameras paints other rows after a wheel step. The ports behind
//! the views are the in-memory ports. Not covered: a person's eye, a real screen, a real camera or player behind the port (Manual).
//! To remove: delete this file.

use iyakki_app_cameras::CamerasApp;
use iyakki_ui_sdk::assistant::Choice;
use iyakki_ui_sdk::cameras::{CamInfo, MemCameras};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, ListCanvas, Op};
use iyakki_ui_sdk::listview::Select;
use iyakki_ui_sdk::look::{Look, Motion};
use iyakki_ui_sdk::media::MemMedia;
use iyakki_ui_sdk::mediaview::MediaView;
use iyakki_ui_sdk::modelpicker::{ModelPicker, Pick};
use iyakki_ui_sdk::modelpickercfg::{ModelNote, ModelPickerConfig, Zone};
use iyakki_ui_sdk::motion::{sliding_bar, spinner};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::table::{Column, Row, Table};
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::R;

const BG: [u8; 3] = [12, 14, 18];

fn blank(w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    iyakki_uikit::theme::with_raw(|| g.clear(rgb(BG[0], BG[1], BG[2])));
    g
}

fn px(g: &Gfx, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * g.width() + x) * 4) as usize;
    let d = g.rgba();
    [d[i], d[i + 1], d[i + 2]]
}

fn differing(a: &Gfx, b: &Gfx) -> usize {
    a.rgba().chunks(4).zip(b.rgba().chunks(4)).filter(|(x, y)| x != y).count()
}

/// The number of pixels that differ from the blank background inside and outside the rectangle.
fn painted(g: &Gfx, r: Rect) -> (usize, usize) {
    let (mut inside, mut outside) = (0, 0);
    for y in 0..g.height() {
        for x in 0..g.width() {
            if px(g, x, y) != BG {
                if (x as f32) >= r.x - 1.0 && (x as f32) <= r.right() + 1.0 && (y as f32) >= r.y - 1.0 && (y as f32) <= r.bottom() + 1.0 {
                    inside += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    (inside, outside)
}

fn raster(w: u32, h: u32, f: &mut dyn FnMut(&mut dyn iyakki_ui_sdk::canvas::Canvas)) -> Gfx {
    let mut g = blank(w, h);
    f(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g
}

fn images(l: &DisplayList) -> Vec<Rect> {
    l.ops.iter().filter_map(|o| if let Op::Image(r, _) = o { Some(*r) } else { None }).collect()
}

// ---- F-SDK-149: the media view ----

fn media_view() -> (MediaView, MemMedia) {
    let m = MemMedia::new();
    m.put_video("clips/one.avi", 10_000, 10, 64, 48);
    let mut v = MediaView::new(Box::new(m.clone()), 1200);
    v.tick();
    v.audio_mut().play_index(0);
    v.tick();
    (v, m)
}

fn media_pixels(v: &mut MediaView, w: u32, h: u32) -> (Gfx, Rect) {
    let th = Look::default().theme;
    let m = Metrics::new(w as f32, h as f32, 1.0, 1.0, false);
    let area = Rect::new(0.0, 0.0, w as f32, h as f32);
    let mut list = ListCanvas::new(w as f32, h as f32);
    v.draw(&mut list, &th, &m, area);
    let pic = images(&list.finish())[0];
    let g = raster(w, h, &mut |c| v.draw(c, &th, &m, area));
    (g, pic)
}

#[test]
fn the_media_view_paints_the_pictures_own_colour_letterboxed_and_a_newer_picture_changes_the_pixels_and_full_screen_paints_more_of_it() {
    let (mut v, mem) = media_view();
    let (g1, r1) = media_pixels(&mut v, 800, 480);
    let (cx, cy) = ((r1.x + r1.w / 2.0) as u32, (r1.y + r1.h / 2.0) as u32);
    let c1 = px(&g1, cx, cy);
    // the in-memory player's picture is a field whose red is the picture number, green 40 and blue 80
    assert_eq!((c1[1], c1[2]), (40, 80), "the centre of the picture is the picture's colour: {c1:?}");
    // letterboxed: the picture keeps its shape and the pixels just outside the picture are not the picture
    assert!((r1.w / r1.h - 64.0 / 48.0).abs() < 0.01, "{r1:?}");
    let beside = px(&g1, (r1.x - 4.0).max(0.0) as u32, cy);
    assert_ne!((beside[1], beside[2]), (40, 80), "beside the picture there is the surface, not the picture: {beside:?}");
    let paint_of_picture = |g: &Gfx| g.rgba().chunks(4).filter(|p| p[1] == 40 && p[2] == 80).count();
    let small = paint_of_picture(&g1);
    assert!(small > 5000, "the picture covers a real area: {small} pixels");
    // five seconds on: a newer picture, other red at the same place
    mem.advance(5000);
    v.tick();
    let (g2, r2) = media_pixels(&mut v, 800, 480);
    assert_eq!(r1, r2, "the same place for the newer picture");
    let c2 = px(&g2, cx, cy);
    assert_ne!(c1[0], c2[0], "the newer picture is another red: {c1:?} then {c2:?}");
    assert_eq!((c2[1], c2[2]), (40, 80));
    // full screen: the same picture over a much larger area of the pane
    assert!(v.key(iyakki_ui_sdk::event::UiKey::Char('f')));
    let (g3, r3) = media_pixels(&mut v, 800, 480);
    assert!(r3.h > r1.h, "full screen draws it larger: {r1:?} then {r3:?}");
    assert!(paint_of_picture(&g3) > small * 3 / 2, "more pixels are the picture in full screen: {} against {small}", paint_of_picture(&g3));
}

// ---- F-SDK-327: the spinner and the sliding bar ----

fn look(reduced: bool) -> Look {
    let mut l = Look::default();
    if reduced {
        l.motion = Motion::Reduced;
    }
    l
}

fn metrics(l: &Look) -> Metrics {
    Metrics::new(400.0, 300.0, 1.0, 1.0, false).with_tokens(iyakki_ui_sdk::tokens::Tokens::of(l))
}

fn spin_pixels(l: &Look, now: u64, turning: bool) -> Gfx {
    let m = metrics(l);
    raster(400, 300, &mut |c| spinner(c, &l.theme, &m, (100.0, 100.0), 12.0, now, turning, l.theme.cyan))
}

fn bar_pixels(l: &Look, bar: Rect, now: u64, moving: bool) -> Gfx {
    let m = metrics(l);
    raster(400, 300, &mut |c| sliding_bar(c, &l.theme, &m, bar, now, moving, l.theme.cyan))
}

#[test]
fn the_spinner_and_the_sliding_bar_change_real_pixels_with_the_clock_stay_in_their_box_and_stand_still_when_quiet_or_calm() {
    let l = look(false);
    let a = spin_pixels(&l, 0, true);
    let b = spin_pixels(&l, 450, true);
    assert!(differing(&a, &b) > 10, "a quarter turn later other pixels are painted: {}", differing(&a, &b));
    assert_eq!(differing(&a, &spin_pixels(&l, 0, true)), 0, "the same clock, the same pixels");
    assert_eq!(differing(&a, &spin_pixels(&l, 1800, true)), 0, "a whole turn (1.8 s) is back where it began");
    assert_eq!(differing(&spin_pixels(&l, 0, false), &spin_pixels(&l, 777, false)), 0, "a quiet one stands still");
    // painted around the point (100, 100) at the radius 12 and nowhere else
    let (inside, outside) = painted(&a, Rect::new(100.0 - 16.0, 100.0 - 16.0, 32.0, 32.0));
    assert!(inside > 10 && outside == 0, "the arc is inside its box: {inside} inside, {outside} outside");
    // the sliding bar: other pixels at another time, nothing outside the track, and a still bar under reduced motion
    let track = Rect::new(20.0, 200.0, 200.0, 8.0);
    let x = bar_pixels(&l, track, 0, true);
    let y = bar_pixels(&l, track, 800, true);
    assert!(differing(&x, &y) > 20, "the lit part slides along the track: {}", differing(&x, &y));
    let (bar_in, bar_out) = painted(&y, track);
    assert!(bar_in > 100 && bar_out == 0, "the bar stays on its track: {bar_in} inside, {bar_out} outside");
    let calm = look(true);
    assert_eq!(differing(&bar_pixels(&calm, track, 0, true), &bar_pixels(&calm, track, 500, true)), 0, "reduced motion: the bar stands still");
    assert_eq!(differing(&spin_pixels(&calm, 0, true), &spin_pixels(&calm, 900, true)), 0, "reduced motion: the spinner stands still");
}

// ---- F-SDK-7803: a table that scrolls sideways ----

fn table() -> Table {
    let cols = vec![
        Column::weight("name", "Name", 3.0).priority(0),
        Column::fixed("port", "Port", 5.0).right().priority(2),
        Column::weight("note", "Note", 2.0).priority(1),
        Column::weight("owner", "Owner", 1.0).priority(3),
        Column::weight("zone", "Zone", 1.0).priority(4),
    ];
    let mut t = Table::new(700, Select::Single, cols);
    t.set_rows(vec![Row::new("a", &["web", "443", "main", "ann", "eu"]), Row::new("b", &["db", "5432", "data", "bob", "us"])]);
    t
}

fn table_pixels(t: &mut Table, w: u32, h: u32) -> Gfx {
    let th = Look::default().theme;
    let m = Metrics::new(w as f32, h as f32, 1.0, 1.0, false);
    raster(w, h, &mut |c| t.draw(c, &th, &m, Rect::new(0.0, 0.0, w as f32, h as f32)))
}

#[test]
fn a_table_that_scrolls_sideways_keeps_every_column_and_paints_other_pixels_after_the_scroll_and_a_wider_column_paints_more() {
    let mut t = table();
    t.set_sideways(true);
    let first = table_pixels(&mut t, 280, 200);
    assert!(t.hidden_columns().is_empty(), "nothing is dropped: {:?}", t.hidden_columns());
    assert_eq!(t.visible_columns()[0], "Name");
    let (ink, _) = painted(&first, Rect::new(0.0, 0.0, 280.0, 200.0));
    assert!(ink > 300, "the table paints a real number of pixels: {ink}");
    t.scroll_columns(2);
    let later = table_pixels(&mut t, 280, 200);
    assert_eq!(t.first_column(), 2);
    assert!(differing(&first, &later) > 300, "after the scroll the run of columns is another: {} pixels differ", differing(&first, &later));
    // the same scroll twice gives the same pixels (the picture is a function of the state)
    assert_eq!(differing(&later, &table_pixels(&mut t, 280, 200)), 0);
    // a width the person sets is drawn: the picked column is wider and the pixels change
    t.scroll_columns(-9);
    let before = table_pixels(&mut t, 280, 200);
    t.set_column_width("name", 20.0);
    let after = table_pixels(&mut t, 280, 200);
    assert!(differing(&before, &after) > 100, "a wider Name column moves the run: {} pixels differ", differing(&before, &after));
}

// ---- F-SDK-942: the list of cameras scrolls ----

fn cameras_host(n: usize, w: u32, h: u32) -> Host<CamerasApp> {
    let mem = MemCameras::new("cameras");
    for i in 0..n {
        mem.add(CamInfo::new(&format!("c{i:02}"), &format!("Camera {i:02}")));
    }
    Host::new(CamerasApp::new(Box::new(mem)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["cameras"])), Box::new(MemWallpaper::default()))
}

fn host_pixels(h: &mut Host<CamerasApp>, w: u32, ht: u32) -> Gfx {
    raster(w, ht, &mut |c| h.draw(c))
}

/// The top edge of the row of the first camera as the frame says it (it moves up out of the pane when the list scrolls down).
fn row_top(h: &mut Host<CamerasApp>) -> Option<f32> {
    h.record().a11y().into_iter().find(|n| n.name.starts_with("[ ] Camera 00")).map(|n| n.rect.y)
}

#[test]
fn the_list_of_cameras_paints_other_rows_after_a_wheel_step_and_comes_back_when_it_scrolls_up() {
    let (w, ht) = (360, 400);
    let mut h = cameras_host(18, w, ht);
    h.tick(0);
    let l = h.record();
    let rows = iyakki_ui_sdk::scrolltest::area_of_prefix(&l, "[ ] Camera").expect("the list shows rows");
    h.mouse(rows.x + rows.w / 2.0, rows.y + rows.h / 2.0, iyakki_ui_sdk::event::Phase::Move, 10);
    let top = host_pixels(&mut h, w, ht);
    assert!(row_top(&mut h).is_some(), "at the top the first camera has its row");
    for _ in 0..3 {
        h.event(&UiEvent::Wheel(-1));
    }
    let down = host_pixels(&mut h, w, ht);
    assert!(row_top(&mut h).is_none(), "the first camera's row has scrolled out of the pane");
    assert!(differing(&top, &down) > 500, "the wheel changed the pixels of the list: {} differ", differing(&top, &down));
    for _ in 0..3 {
        h.event(&UiEvent::Wheel(1));
    }
    let back = host_pixels(&mut h, w, ht);
    assert_eq!(differing(&top, &back), 0, "scrolled back up, the very same pixels as at the top");
}

// ---- F-SDK-9926, 9929, 9930, 9932: the model picker's run-time items ----

fn typed(id: &str, provider: &str, name: &str) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), ..Default::default() }
}

fn picker(cfg: ModelPickerConfig) -> ModelPicker {
    let mut p = ModelPicker::new(11000);
    p.configure(cfg);
    p.open(&[Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }, typed("claude/sonnet", "Claude", "Sonnet 5.5"), typed("gpt/mini", "GPT", "Mini"), typed("ollama/lan", "Ollama", "Desk box")], 0);
    p
}

fn picker_pixels(p: &mut ModelPicker) -> Gfx {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 900.0, 1.0, 1.0, false);
    raster(800, 900, &mut |c| p.draw(c, &th, &m, Rect::new(0.0, 0.0, 800.0, 900.0)))
}

fn control(p: &mut ModelPicker, name: &str) -> u32 {
    let th = Look::default().theme;
    let m = Metrics::new(800.0, 900.0, 1.0, 1.0, false);
    let mut c = ListCanvas::new(800.0, 900.0);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, 800.0, 900.0));
    c.finish().ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}"))
}

#[test]
fn the_model_pickers_items_paint_real_pixels_chips_a_chosen_zone_a_footer_a_fit_hint_and_the_typed_custom_id() {
    use iyakki_ui_sdk::event::UiKey;
    let plain = picker_pixels(&mut picker(ModelPickerConfig::default()));
    let (ink, _) = painted(&plain, Rect::new(0.0, 0.0, 800.0, 900.0));
    assert!(ink > 2000, "the dialog paints a real picture: {ink} pixels");
    // F-SDK-9929: the zone chips are a row of chips that is not there by default; a chosen zone paints other groups
    let cfg = ModelPickerConfig::default().zone_chips(true).zone_of("claude/sonnet", Zone::Internet).zone_of("gpt/mini", Zone::Local).zone_of("ollama/lan", Zone::Network);
    let mut z = picker(cfg);
    let chips = picker_pixels(&mut z);
    assert!(differing(&plain, &chips) > 300, "the chips are painted: {} pixels differ", differing(&plain, &chips));
    let a = control(&mut z, "Network zone");
    z.action(a);
    let network = picker_pixels(&mut z);
    assert!(differing(&chips, &network) > 300, "a chosen zone paints other groups: {} pixels differ", differing(&chips, &network));
    let a = control(&mut z, "All zones");
    z.action(a);
    assert_eq!(differing(&chips, &picker_pixels(&mut z)), 0, "All zones: the very same pixels as before the choice");
    // F-SDK-9930: the models the key cannot use are hidden and a footer line is painted
    let mut h = picker(ModelPickerConfig::default().hide_unusable(true, &["gpt/mini", "claude/sonnet"], "the active key cannot use them"));
    let hidden = picker_pixels(&mut h);
    assert!(differing(&plain, &hidden) > 300, "fewer groups and a footer: {} pixels differ", differing(&plain, &hidden));
    // F-SDK-9932: the fit hint and the Model id line of the focused model
    let note = ModelNote::new("gpt/mini").with_fit("Fits this computer: needs 8 GB").with_model_id("gpt-mini-2026");
    let mut off = picker(ModelPickerConfig::default().model_note(note.clone()));
    off.text("Mini");
    let mut on = picker(ModelPickerConfig::default().hardware_fit(true).model_id_line(true).model_note(note));
    on.text("Mini");
    assert!(differing(&picker_pixels(&mut off), &picker_pixels(&mut on)) > 200, "the two lines are painted only when the items are on");
    // F-SDK-9926: the custom id row: typing paints the typed id, a refusal paints one sentence, a good id closes the dialog
    let mut c = picker(ModelPickerConfig::default().with_custom_model(true));
    c.text("custom");
    c.key(UiKey::Enter);
    let empty = picker_pixels(&mut c);
    c.text("gpt 5");
    let typed_px = picker_pixels(&mut c);
    assert!(differing(&empty, &typed_px) > 100, "the typed id is painted: {} pixels differ", differing(&empty, &typed_px));
    c.key(UiKey::Enter);
    assert!(c.is_open() && c.note().contains("spaces"), "{}", c.note());
    assert!(differing(&typed_px, &picker_pixels(&mut c)) > 100, "the refusal sentence is painted");
    for _ in 0..5 {
        c.key(UiKey::Backspace);
    }
    c.text("gpt-5.5");
    c.key(UiKey::Enter);
    assert!(!c.is_open());
    assert_eq!(c.take_pick(), Some(Pick::Custom("gpt-5.5".into())));
}

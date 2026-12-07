use crate::canvas::{Hit, Role};
use crate::cards::*;
use crate::geom::Rect;
use crate::list::{DisplayList, Op};
use crate::look::Look;
use crate::widgetcheck_tests::*;
use crate::widgets::series_color;

fn th() -> crate::theme::Theme {
    Look::default().theme
}

fn stats() -> Vec<Stat<'static>> {
    vec![
        Stat { label: "Memory", value: "6.2 GB", detail: "of 16 GB in use", tone: Tone::Neutral, action: None },
        Stat { label: "Disk", value: "91 %", detail: "almost full", tone: Tone::Warn, action: Some(40) },
        Stat { label: "Updates", value: "3", detail: "ready to install", tone: Tone::Accent, action: None },
        Stat { label: "Battery", value: "100 %", detail: "charging", tone: Tone::Ok, action: None },
        Stat { label: "Errors", value: "2", detail: "in the last hour", tone: Tone::Err, action: None },
    ]
}

#[test]
fn a_section_title_draws_its_words_and_a_rule_and_says_how_high_it_is() {
    let mut used = 0.0;
    let d = record(600.0, 300.0, false, 1.0, &mut |c, th, m, r| used = section_title(c, th, m, r, "Network"));
    assert!(d.texts().contains(&"Network"));
    assert!(used > 18.0 && used < 60.0, "{used}");
    let (r, h) = hit_named(&d, "Network");
    assert_eq!((h.role, r.h), (Role::Text, used));
    assert!(d.ops.iter().any(|o| matches!(o, Op::Rect(r, c) if r.w == 600.0 && *c == th().border)), "the rule runs the whole width");
    // a title longer than the width is shortened
    let d = record(120.0, 100.0, false, 1.0, &mut |c, th, m, r| {
        section_title(c, th, m, r, "A very long section title that cannot fit");
    });
    assert!(d.texts()[0].ends_with('\u{2026}'));
}

#[test]
fn a_badge_is_a_pill_in_the_colour_of_its_tone_with_readable_ink_and_never_wider_than_it_may_be() {
    let t = th();
    for (tone, want) in [(Tone::Ok, t.ok), (Tone::Warn, t.amber), (Tone::Err, t.err), (Tone::Accent, t.accent), (Tone::Neutral, t.card_sel)] {
        let mut r = Rect::default();
        let d = record(300.0, 100.0, false, 1.0, &mut |c, th, m, _| r = badge(c, th, m, (10.0, 20.0), 200.0, "Online", tone));
        assert!(d.ops.iter().any(|o| matches!(o, Op::RoundRect(b, _, c) if *c == want && *b == r)), "{tone:?}: a pill in the tone's colour");
        assert_eq!((r.x, r.y), (10.0, 20.0));
        assert_eq!(hit_named(&d, "Online").1.role, Role::Text);
    }
    let mut r = Rect::default();
    let d = record(300.0, 100.0, false, 1.0, &mut |c, th, m, _| r = badge(c, th, m, (0.0, 0.0), 60.0, "A long state word", Tone::Ok));
    assert!(r.w <= 60.0 + 0.01 && d.texts()[0].ends_with('\u{2026}'), "{r:?} {:?}", d.texts());
}

#[test]
fn a_chip_is_a_pressable_button_that_says_whether_it_is_chosen() {
    let d = record(400.0, 200.0, true, 1.0, &mut |c, th, m, _| {
        let a = chip(c, th, m, (0.0, 0.0), 400.0, "Today", true, 7);
        chip(c, th, m, (a.right() + 8.0, 0.0), 400.0, "This week", false, 8);
    });
    let (r, h) = hit_named(&d, "Today");
    assert_eq!((h.action, h.role), (7, Role::Button));
    assert!(h.state & Hit::SELECTED != 0 && r.h >= 44.0);
    let (r2, h2) = hit_named(&d, "This week");
    assert_eq!((h2.action, h2.state), (8, 0));
    assert!(r2.x >= r.right(), "side by side");
    check_hits(&d, Rect::new(0.0, 0.0, 400.0, 200.0), &metrics(400.0, 200.0, true, 1.0), "chip");
    // too long for its room: shortened, never wider than the room
    let mut w = 0.0;
    record(400.0, 200.0, false, 1.0, &mut |c, th, m, _| w = chip(c, th, m, (0.0, 0.0), 80.0, "A very long suggestion to press", false, 1).w);
    assert!(w <= 80.01, "{w}");
}

#[test]
fn a_progress_bar_shows_the_share_limits_it_to_zero_to_one_and_reads_as_label_and_value() {
    let t = th();
    for (f, want) in [(0.5f32, 0.5f32), (-3.0, 0.0), (7.0, 1.0), (f32::NAN, 0.0), (f32::INFINITY, 0.0)] {
        let mut used = Rect::default();
        let d = record(400.0, 100.0, false, 1.0, &mut |c, th, m, r| used = progress_bar(c, th, m, r, "Storage", f, "40 %", Tone::Neutral));
        let fills: Vec<Rect> = d.ops.iter().filter_map(|o| if let Op::RoundRect(r, _, c) = o { (*c == t.accent).then_some(*r) } else { None }).collect();
        if want == 0.0 {
            assert!(fills.is_empty(), "{f}: nothing drawn for an empty bar");
        } else {
            assert!((fills[0].w / 400.0 - want).abs() < 0.01, "{f}: {fills:?}");
        }
        assert!(used.h > 14.0 && used.bottom() <= 100.0);
        let (_, h) = hit_named(&d, "Storage");
        assert_eq!((h.role, h.value.as_str()), (Role::Text, "40 %"));
    }
    // a tone colours the fill
    let d = record(400.0, 100.0, false, 1.0, &mut |c, th, m, r| {
        progress_bar(c, th, m, r, "Disk", 0.9, "90 %", Tone::Err);
    });
    assert!(d.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == t.err)));
    // a tiny share is still a stub as high as the bar
    let d = record(400.0, 100.0, false, 1.0, &mut |c, th, m, r| {
        progress_bar(c, th, m, r, "x", 0.001, "", Tone::Ok);
    });
    let fill = d.ops.iter().find_map(|o| if let Op::RoundRect(r, _, c) = o { (*c == t.ok).then_some(*r) } else { None }).unwrap();
    assert!(fill.w >= fill.h - 0.01);
}

#[test]
fn a_stat_card_shows_label_value_and_detail_is_a_button_only_when_given_an_action_and_cuts_long_words() {
    let s = stats();
    let d = record(300.0, 200.0, false, 1.0, &mut |c, th, m, _| {
        stat_card(c, th, m, Rect::new(0.0, 0.0, 280.0, 120.0), &s[1]);
        stat_card(c, th, m, Rect::new(0.0, 130.0, 280.0, 70.0), &s[0]);
    });
    for t in ["Disk", "91 %", "almost full", "Memory", "6.2 GB"] {
        assert!(d.texts().contains(&t), "{t} in {:?}", d.texts());
    }
    let (_, disk) = hit_named(&d, "Disk: 91 %");
    assert_eq!((disk.role, disk.action, disk.value.as_str()), (Role::Button, 40, "almost full"));
    assert_eq!(hit_named(&d, "Memory: 6.2 GB").1.role, Role::Text);
    // the value is in the tone's colour
    let t = th();
    assert!(d.ops.iter().any(|o| matches!(o, Op::Text { text, color, .. } if text == "91 %" && *color == t.amber)));
    // a card too low for the detail leaves it out, it does not draw below itself
    let low = record(300.0, 200.0, false, 1.0, &mut |c, th, m, _| {
        stat_card(c, th, m, Rect::new(0.0, 0.0, 280.0, 40.0), &s[0]);
    });
    assert!(!low.texts().contains(&"of 16 GB in use"));
    let long = Stat { label: "A very long label of a stat", value: "123 456 789 012 345", detail: "", tone: Tone::Neutral, action: None };
    let d = record(160.0, 200.0, false, 1.0, &mut |c, th, m, _| {
        stat_card(c, th, m, Rect::new(0.0, 0.0, 150.0, 120.0), &long);
    });
    assert!(d.texts().iter().all(|t| t.ends_with('\u{2026}') || t.len() < 14), "{:?}", d.texts());
}

#[test]
fn a_grid_of_cards_uses_as_many_columns_as_fit_and_leaves_out_rows_that_do_not() {
    let s = stats();
    let wide = record(1280.0, 720.0, false, 1.0, &mut |c, th, m, r| {
        let used = stat_grid(c, th, m, r, &s);
        assert!(used > 0.0);
    });
    let ys: std::collections::BTreeSet<i32> = hits(&wide).iter().map(|(r, _)| r.y as i32).collect();
    assert_eq!(ys.len(), 2, "five cards in four columns: two rows");
    let narrow = record(320.0, 1200.0, true, 1.0, &mut |c, th, m, r| {
        stat_grid(c, th, m, r, &s);
    });
    let xs: std::collections::BTreeSet<i32> = hits(&narrow).iter().map(|(r, _)| r.x as i32).collect();
    assert_eq!(xs.len(), 2, "two columns on a phone at normal text");
    let big = record(320.0, 2400.0, true, 3.0, &mut |c, th, m, r| {
        stat_grid(c, th, m, r, &s);
    });
    let xs: std::collections::BTreeSet<i32> = hits(&big).iter().map(|(r, _)| r.x as i32).collect();
    assert_eq!(xs.len(), 1, "one column when the text is three times larger");
    let short = record(320.0, 200.0, true, 1.0, &mut |c, th, m, r| {
        stat_grid(c, th, m, r, &s);
    });
    assert!(hits(&short).len() < 5, "rows that do not fit are not drawn: {}", hits(&short).len());
    assert_eq!(record(320.0, 200.0, true, 1.0, &mut |c, th, m, r| assert_eq!(stat_grid(c, th, m, r, &[]), 0.0)).ops.len(), 0);
}

#[test]
fn a_legend_gives_each_series_its_swatch_in_the_charts_colour_and_goes_on_to_the_next_line() {
    let t = th();
    let labels = ["claude-sonnet", "gpt-4o", "llama3.2:3b", "mistral", "gemini-flash", "qwen3"];
    let colors: Vec<_> = (0..labels.len()).map(|i| series_color(&t, i)).collect();
    let mut used = 0.0;
    let d = record(260.0, 300.0, false, 1.0, &mut |c, th, m, r| used = legend(c, th, m, r, &labels, &colors));
    for (i, l) in labels.iter().enumerate() {
        assert!(d.texts().contains(l), "{l}");
        assert!(d.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == colors[i])), "swatch {i}");
    }
    let ys: std::collections::BTreeSet<i32> = hits(&d).iter().map(|(r, _)| r.y as i32).collect();
    assert!(ys.len() >= 2 && used > 30.0, "wrapped: {ys:?} {used}");
    // with no colours given the series colours are used
    let d = record(600.0, 100.0, false, 1.0, &mut |c, th, m, r| {
        legend(c, th, m, r, &["a", "b"], &[]);
    });
    assert!(d.ops.iter().any(|o| matches!(o, Op::RoundRect(_, _, c) if *c == series_color(&t, 1))));
}

#[test]
fn an_empty_state_centres_a_title_some_words_and_a_button_and_shortens_words_before_the_button() {
    let mut used = Rect::default();
    let d = record(600.0, 400.0, false, 1.0, &mut |c, th, m, r| used = empty_state(c, th, m, r, "No backups yet", "Back up your files to keep them safe if this computer is lost.", Some(("Back up now", 90))));
    assert!(d.texts().contains(&"No backups yet"));
    let (b, h) = hit_named(&d, "Back up now");
    assert_eq!((h.role, h.action), (Role::Button, 90));
    assert!(((b.x + b.w / 2.0) - 300.0).abs() < 1.0, "centred: {b:?}");
    assert!(used.y > 40.0 && used.bottom() < 360.0, "in the middle of the room: {used:?}");
    let d = record(600.0, 400.0, false, 1.0, &mut |c, th, m, r| {
        empty_state(c, th, m, r, "Nothing here", "", None);
    });
    assert!(hits(&d).iter().all(|(_, h)| h.role == Role::Text), "no button was asked for");
    let d = record(320.0, 150.0, true, 1.0, &mut |c, th, m, r| {
        empty_state(c, th, m, r, "No backups yet", &"Many words. ".repeat(30), Some(("Back up now", 90)));
    });
    hit_named(&d, "Back up now");
    check_hits(&d, Rect::new(0.0, 0.0, 320.0, 150.0), &metrics(320.0, 150.0, true, 1.0), "empty");
}

/// A page made of every part, in a pane of the given size: nothing leaves the pane, every pressed thing is big enough.
fn page(c: &mut dyn crate::canvas::Canvas, th: &crate::theme::Theme, m: &crate::size::Metrics, r: Rect) {
    let g = m.gutter();
    let (mut y, w) = (r.y, r.w);
    y += section_title(c, th, m, Rect::new(r.x, y, w, 100.0), "Overview") + g;
    y += stat_grid(c, th, m, Rect::new(r.x, y, w, (r.bottom() - y).max(0.0)), &stats()) + g;
    let _ = y;
}

#[test]
fn every_part_stays_inside_the_pane_and_every_pressed_thing_is_big_enough_at_five_sizes_and_both_text_sizes() {
    let s = stats();
    let labels = ["claude-sonnet", "gpt-4o", "llama3.2:3b"];
    for (w, h, touch) in SIZES {
        for scale in SCALES {
            let area = Rect::new(0.0, 0.0, w, h);
            let m = metrics(w, h, touch, scale);
            for name in ["page", "progress", "legend", "empty", "chips", "badge", "card"] {
                let d: DisplayList = record(w, h, touch, scale, &mut |c, th, m, r| match name {
                    "page" => page(c, th, m, r),
                    "progress" => {
                        progress_bar(c, th, m, r, "Storage used by backups and caches", 0.4, "40 %", Tone::Warn);
                    }
                    "legend" => {
                        legend(c, th, m, r, &labels, &[]);
                    }
                    "empty" => {
                        empty_state(c, th, m, r, "No backups yet", "Back up your files.", Some(("Back up now", 3)));
                    }
                    "chips" => {
                        let a = chip(c, th, m, (r.x, r.y), r.w, "Today", true, 1);
                        chip(c, th, m, (r.x, a.bottom() + 4.0), r.w, "This week and all the weeks before it", false, 2);
                    }
                    "badge" => {
                        badge(c, th, m, (r.x, r.y), r.w, "Online since this morning", Tone::Ok);
                    }
                    _ => {
                        let h = stat_card_height(m);
                        stat_card(c, th, m, Rect::new(r.x, r.y, r.w, h), &s[1]);
                    }
                });
                let n = check_hits(&d, area, &m, name);
                check_ink_inside(&d, area, name);
                assert!(n >= 1, "{name} {w}x{h} text {scale}: nothing to read");
            }
        }
    }
}

#[test]
fn an_empty_state_can_carry_an_icon_above_its_words_inside_the_room() {
    for (w, h, touch, scale) in [(600.0f32, 400.0f32, false, 1.0f32), (320.0, 480.0, true, 3.0)] {
        let mut used = Rect::default();
        let d = record(w, h, touch, scale, &mut |c, th, m, r| used = empty_state_icon(c, th, m, r, "disks", "No disks", "Plug one in.", Some(("Scan", 5))));
        let paths = d.ops.iter().filter(|o| matches!(o, Op::Path { .. })).count();
        assert!(paths >= 2, "the icon is drawn from paths: {paths}");
        let (title, _) = hit_named(&d, "No disks");
        let first_y = d
            .ops
            .iter()
            .find_map(|o| match o {
                Op::Path { segs, .. } => match segs[0] {
                    crate::path::Seg::Move(_, y) => Some(y),
                    _ => None,
                },
                _ => None,
            })
            .unwrap();
        assert!(first_y < title.y, "the icon is above the title");
        assert!(used.y >= -0.5 && used.bottom() <= h + 0.5, "{used:?}");
        check_hits(&d, Rect::new(0.0, 0.0, w, h), &metrics(w, h, touch, scale), "empty_state_icon");
    }
}

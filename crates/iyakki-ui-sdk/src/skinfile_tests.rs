//! F-SDK-3900 (2026-12-03, lane V): a skin text (the format of F-SDK-807: `skin` and `theme` blocks and the selector blocks) is kept as ONE file in the
//! person's profile, read strictly at start, and set by the chat tool `display_skin_set` only after the person said yes. Written before the code (TDD-RULE).
//! To remove: delete this file, `skinfile.rs` and their two lines in lib.rs.

use crate::skinfile::*;
use crate::stylesheet::SAMPLE_SHEET;

#[test]
fn nothing_kept_is_not_a_skin_and_a_kept_good_text_is_read_back_whole() {
    let mut s = MemorySkinStore::default();
    assert_eq!(load_at_start(&s, "ana"), StartSkin::None, "no file: the person's chosen Look alone draws");
    assert!(s.write("ana", SAMPLE_SHEET).is_ok());
    match load_at_start(&s, "ana") {
        StartSkin::Loaded(sheet) => {
            assert!(sheet.theme.is_some(), "the sample carries a theme block");
        }
        other => panic!("a good text must load, got {other:?}"),
    }
    assert_eq!(load_at_start(&s, "bob"), StartSkin::None, "one file per person");
}

#[test]
fn a_bad_text_is_refused_in_words_that_name_every_line_and_nothing_is_kept() {
    let mut s = MemorySkinStore::default();
    let bad = "skin { base: nowhere; }\nbutton.huge { glow: 1; }\n";
    let e = check_text(bad).unwrap_err();
    assert!(e.contains("line 1") && e.contains("line 2"), "every problem is named with its line: {e}");
    let r = apply(&mut s, "ana", bad, Approval::Yes);
    assert!(matches!(r, SkinSet::Refused(ref w) if w.contains("line 1") && w.contains("line 2")), "{r:?}");
    assert_eq!(load_at_start(&s, "ana"), StartSkin::None, "a refused text leaves no file");
}

#[test]
fn a_file_that_went_bad_on_disk_is_reported_and_never_replaces_the_look() {
    let mut s = MemorySkinStore::default();
    s.put_raw("ana", "skin { glow: banana; }");
    match load_at_start(&s, "ana") {
        StartSkin::Refused(w) => assert!(w.contains("line 1"), "{w}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn setting_a_skin_asks_first_and_writes_only_after_the_yes() {
    let mut s = MemorySkinStore::default();
    assert_eq!(apply(&mut s, "ana", SAMPLE_SHEET, Approval::Ask), SkinSet::NeedsApproval, "no yes yet: asks and writes nothing");
    assert_eq!(load_at_start(&s, "ana"), StartSkin::None);
    assert_eq!(apply(&mut s, "ana", SAMPLE_SHEET, Approval::No), SkinSet::Declined, "a no writes nothing");
    assert_eq!(load_at_start(&s, "ana"), StartSkin::None);
    assert_eq!(apply(&mut s, "ana", SAMPLE_SHEET, Approval::Yes), SkinSet::Kept);
    assert!(matches!(load_at_start(&s, "ana"), StartSkin::Loaded(_)));
}

#[test]
fn a_text_over_the_limit_and_a_name_that_is_not_a_person_are_refused() {
    let mut s = MemorySkinStore::default();
    let big = format!("/* {} */", "x".repeat(9000));
    assert!(matches!(apply(&mut s, "ana", &big, Approval::Yes), SkinSet::Refused(_)));
    assert!(matches!(apply(&mut s, "../../etc", SAMPLE_SHEET, Approval::Yes), SkinSet::Refused(ref w) if w.contains("name")));
    assert!(matches!(apply(&mut s, "", SAMPLE_SHEET, Approval::Yes), SkinSet::Refused(_)));
    assert_eq!(file_name("An A!"), None, "only letters, digits, - and _ are a person's file name");
    assert_eq!(file_name("ana").as_deref(), Some("skin-ana.css"));
}

#[test]
fn taking_the_skin_away_asks_too_and_the_tool_is_named_and_declared() {
    let mut s = MemorySkinStore::default();
    apply(&mut s, "ana", SAMPLE_SHEET, Approval::Yes);
    assert_eq!(remove(&mut s, "ana", Approval::Ask), SkinSet::NeedsApproval);
    assert!(matches!(load_at_start(&s, "ana"), StartSkin::Loaded(_)), "still there");
    assert_eq!(remove(&mut s, "ana", Approval::Yes), SkinSet::Kept);
    assert_eq!(load_at_start(&s, "ana"), StartSkin::None);
    assert_eq!(TOOL_NAME, "display_skin_set");
    assert!(TOOL_ASKS, "the tool changes how the whole screen looks: it always asks");
}

#[test]
fn a_refusal_text_never_panics_on_hostile_input() {
    for t in ["", "}", "{", "skin {", "/*", "theme { accent: #zzzzzz }", "\u{0}\u{1}", &"{".repeat(9000)] {
        let _ = check_text(t);
    }
}

// ---- the part that reaches the product (F-SDK-3900, 2026-12-02 lane M1): the file in the profile, the call at start, what the apps then draw ----

use crate::skin::Skin;
use iyakki_uikit::look::Look;

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-skinfile-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_folder_store_keeps_the_text_in_the_persons_own_file() {
    let d = scratch("dir");
    let mut st = DirSkinStore::new(&d);
    assert_eq!(apply(&mut st, "ana", SAMPLE_SHEET, Approval::Yes), SkinSet::Kept);
    assert!(d.join("themes/ana/skin-ana.css").is_file(), "one file per person, named by file_name");
    assert!(matches!(load_at_start(&st, "ana"), StartSkin::Loaded(_)));
    assert_eq!(load_at_start(&st, "bob"), StartSkin::None);
    assert_eq!(remove(&mut st, "ana", Approval::Yes), SkinSet::Kept);
    assert!(!d.join("themes/ana/skin-ana.css").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_loaded_skin_is_what_the_apps_draw_with_until_it_is_taken_away() {
    let mut st = MemorySkinStore::default();
    st.put_raw("ana", SAMPLE_SHEET);
    let plain = Skin::of(&Look::default()).to_text();
    let said = install_at_start(&st, "ana", false);
    assert!(said.contains("in use"), "{said}");
    assert_ne!(Skin::of(&Look::default()).to_text(), plain, "the sheet's skin (futuristic, brighter) replaces the preset of the Look");
    assert!(iyakki_uikit::theme::is_custom(), "the sheet carries a theme block: it is the theme in force");
    assert_eq!(status(), said);
    let said = install_at_start(&st, "bob", false);
    assert!(said.contains("no skin file"), "{said}");
    assert_eq!(Skin::of(&Look::default()).to_text(), plain, "no file: the Look the person chose draws alone");
    assert!(!iyakki_uikit::theme::is_custom(), "the theme the file set goes with it");
}

#[test]
fn a_file_that_went_bad_is_said_in_words_and_changes_nothing_that_is_drawn() {
    let mut st = MemorySkinStore::default();
    st.put_raw("ana", "skin { glow: banana; }");
    let plain = Skin::of(&Look::default()).to_text();
    let said = install_at_start(&st, "ana", false);
    assert!(said.contains("refused") && said.contains("line 1"), "{said}");
    assert_eq!(Skin::of(&Look::default()).to_text(), plain);
}

/// F-SDK-808 (lane M1): a person can choose the accent pair of the Radio dial and bars: the `pair` of the skin file is what `effects::accent_pair` returns.
#[test]
fn the_pair_of_the_skin_file_is_the_two_accents_the_radio_draws_with() {
    let mut st = MemorySkinStore::default();
    st.put_raw("ana", "skin { pair: #ff8800, #00ff88; }");
    let look = Look::default();
    let metrics = || crate::size::Metrics::new(400.0, 300.0, 1.0, 1.0, false).with_skin(Skin::of(&look));
    let before = crate::effects::accent_pair(&metrics(), &look.theme);
    install_at_start(&st, "ana", false);
    let after = crate::effects::accent_pair(&metrics(), &look.theme);
    assert_eq!((after.0[0], after.0[1], after.0[2]), (255, 136, 0), "the first accent is the file's");
    assert_eq!((after.1[0], after.1[1], after.1[2]), (0, 255, 136), "and the second");
    assert_ne!(before, after);
    install_at_start(&st, "bob", false);
    assert_eq!(crate::effects::accent_pair(&metrics(), &look.theme), before, "no file: the theme's cyan and magenta again");
}

#[test]
fn high_contrast_overrules_the_skin_file() {
    let mut st = MemorySkinStore::default();
    st.put_raw("ana", SAMPLE_SHEET);
    let plain = Skin::of(&Look::default()).to_text();
    let said = install_at_start(&st, "ana", true);
    assert!(said.contains("High contrast"), "{said}");
    assert_eq!(Skin::of(&Look::default()).to_text(), plain);
    assert!(!iyakki_uikit::theme::is_custom());
}

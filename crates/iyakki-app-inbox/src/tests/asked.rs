//! The small pictures of motion notes, the secrets the assistant asked for and the questions about the person's browser (F-SDK-1002, F-SDK-1003). A submodule of the app's tests:
//! the helpers are the parent's.

use super::*;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};
use iyakki_ui_sdk::inbox::{Answer, ConsentKind};

/// A small picture: `w` x `h` pixels of one grey.
fn grey(w: u32, h: u32, v: u8) -> Image {
    Image { format: ImageFormat::Rgba, width: w, height: h, seq: 1, data: std::sync::Arc::new((0..w * h).flat_map(|_| [v, v, v, 255]).collect()) }
}

fn questions(mem: &MemInbox) -> (String, String, String) {
    let s = mem.add_secret_request("svc.nas", "SFTP password for the NAS", "password");
    let look = mem.add_browser_question(ConsentKind::Look, "bank.example", "May the assistant look at bank.example?", "", &[(Answer::Allow, "Allow"), (Answer::AllowSession, "Allow for this visit"), (Answer::Deny, "Deny")]);
    let hand = mem.add_browser_question(ConsentKind::Handover, "shop.example", "Your turn: enter the code", "Type the code from the text message, then press Continue.", &[(Answer::Continue, "Continue"), (Answer::NotNow, "Cancel")]);
    (s, look, hand)
}

#[test]
fn a_motion_note_shows_its_small_picture_and_a_picture_that_cannot_be_read_is_left_out() {
    let mem = MemInbox::empty();
    let a = mem.add_note_at(Kind::Info, "Motion at the door", "front camera", "cameras", None, DEMO_NOW - 5);
    let b = mem.add_note_at(Kind::Info, "Motion in the garden", "back camera", "cameras", None, DEMO_NOW - 9);
    mem.set_picture(&a, grey(64, 48, 90));
    // a picture whose bytes do not match its size is refused by the app, the note stays without it
    mem.set_picture(&b, Image { format: ImageFormat::Rgba, width: 64, height: 48, seq: 1, data: std::sync::Arc::new(vec![0; 12]) });
    let mut h = host(&mem);
    let l = h.record();
    let pics: Vec<_> = l.ops.iter().filter(|o| matches!(o, Op::Image(..))).collect();
    assert_eq!(pics.len(), 1, "one picture is drawn, the unreadable one is not");
    let Op::Image(r, _) = pics[0] else { unreachable!() };
    let row = l.a11y().into_iter().find(|n| n.name == "Unread: Motion at the door").expect("the row is named");
    assert!(r.x >= row.rect.x && r.x + r.w <= row.rect.x + row.rect.w && r.y >= row.rect.y - 0.5 && r.y + r.h <= row.rect.y + row.rect.h + 0.5, "the picture is inside its row: {r:?} in {:?}", row.rect);
    assert!(has_text(&l, "Motion at the door") && has_text(&l, "Motion in the garden"));
    // a note that goes away takes its picture with it
    mem.change_notes(|n| n.retain(|x| x.id != a));
    h.tick(1000);
    assert!(!h.record().ops.iter().any(|o| matches!(o, Op::Image(..))));
}

#[test]
fn a_secret_is_typed_in_a_masked_field_goes_to_the_vault_and_is_never_written_anywhere_else() {
    let mem = MemInbox::empty();
    let (sid, _, _) = questions(&mem);
    let mut h = host(&mem);
    key(&mut h, '3');
    let rows: Vec<String> = h.app.approval_rows().iter().map(|a| a.tool.clone()).collect();
    assert_eq!(rows, ["vault_request", "browser_consent", "browser_consent"]);
    let l = h.record();
    assert!(has_text(&l, "Secret wanted: SFTP password for the NAS") && has_control(&l, "Enter secret") && has_control(&l, "Not now"), "{:?}", names(&l));
    // the first row is the secret: Enter secret opens the private form
    key(&mut h, 'y');
    assert!(h.app.in_form());
    assert!(has_text(&h.record(), "Enter secret: SFTP password for the NAS"));
    assert_eq!(h.app.form_value(0), "svc.nas");
    // the value is typed; no frame shows it, the field is masked
    let secret = "Sup3r-Secret!";
    press(&mut h, UiKey::Tab);
    typed(&mut h, secret);
    let during = h.record();
    assert!(!during.to_text().contains(secret) && !names(&during).iter().any(|n| n.contains(secret)), "the typed value is masked in the frame");
    h.app.submit_form();
    assert!(!h.app.in_form(), "{:?}", h.app.form_error());
    assert_eq!(mem.vault(), vec![("svc.nas".to_string(), secret.to_string())], "straight to the vault under the name");
    assert!(mem.secret_requests_now().is_empty());
    // nowhere else: not the audit, not the words of the screen, not any frame, not a tool's answer
    assert!(mem.audit_lines().contains(&"vault.user.set svc.nas".to_string()), "{:?}", mem.audit_lines());
    assert!(mem.audit_lines().iter().all(|l| !l.contains(secret)));
    assert_eq!(h.app.status().unwrap().0, "Stored as uvault:svc.nas.");
    assert!(!h.record().to_text().contains(secret));
    assert!(!call(&mut h, "inbox_questions_list", "{}").unwrap().contains(secret) && !call(&mut h, "inbox_approvals_list", "{}").unwrap().contains(secret));
    assert!(h.app.approval_rows().iter().all(|a| a.call_id != sid));
}

#[test]
fn a_secret_form_that_is_cancelled_sends_nothing_and_a_refused_store_keeps_the_form_in_words() {
    let mem = MemInbox::empty();
    questions(&mem);
    let mut h = host(&mem);
    key(&mut h, '3');
    key(&mut h, 'y');
    press(&mut h, UiKey::Tab);
    typed(&mut h, "never-sent");
    press(&mut h, UiKey::Esc);
    assert!(!h.app.in_form() && mem.vault().is_empty() && mem.secret_requests_now().len() == 1);
    assert!(!h.record().to_text().contains("never-sent"));
    // a form without a value is not sent
    key(&mut h, 'y');
    h.app.submit_form();
    assert!(h.app.in_form() && mem.vault().is_empty(), "the empty secret stays in the form");
    // the vault refuses: the form stays with the sentence
    mem.fail_with(Some("the vault is locked"));
    press(&mut h, UiKey::Tab);
    typed(&mut h, "abc");
    h.app.submit_form();
    assert!(h.app.in_form() && h.app.form_error().as_deref() == Some("the vault is locked"), "{:?}", h.app.form_error());
    mem.fail_with(None);
    // a request answered elsewhere is reported, not stored twice
    mem.change_secret_requests(|r| r.clear());
    h.app.submit_form();
    assert!(h.app.form_error().is_some() && mem.vault().is_empty());
}

#[test]
fn not_now_tells_the_assistant_no_and_writes_the_audit_line_without_any_value() {
    let mem = MemInbox::empty();
    questions(&mem);
    let mut h = host(&mem);
    key(&mut h, '3');
    key(&mut h, 'n');
    assert!(mem.secret_requests_now().is_empty() && mem.vault().is_empty());
    assert!(mem.audit_lines().iter().any(|l| l == "inbox.reject vault_request: needs a secret: SFTP password for the NAS"), "{:?}", mem.audit_lines());
    assert_eq!(h.app.status().unwrap().0, "Cancelled; the assistant was told you chose not to.");
}

#[test]
fn a_browser_question_opens_a_dialog_with_its_own_answers_and_only_a_choice_answers_it() {
    let mem = MemInbox::empty();
    let (_, look, hand) = questions(&mem);
    let mut h = host(&mem);
    key(&mut h, '3');
    // the question's own words are in the dialog; Escape is the question's "no"
    h.app.choose(1);
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "May the assistant look at bank.example?") && has_text(&l, "It will not click or type") && has_control(&l, "Allow for this visit"), "{:?}", names(&l));
    press(&mut h, UiKey::Esc);
    assert_eq!(mem.browser_answers(), vec![(look, Answer::Deny)]);
    // a tap on an answer answers with that one
    h.tick(1000);
    h.app.choose(1);
    assert_eq!(h.app.approval_rows()[1].call_id, hand);
    press(&mut h, UiKey::Enter);
    tap(&mut h, "Continue");
    assert_eq!(mem.browser_answers().last(), Some(&(hand, Answer::Continue)));
    assert!(mem.questions_now().is_empty());
}

#[test]
fn say_no_uses_the_questions_own_refusal_and_a_handover_is_answered_in_its_dialog() {
    let mem = MemInbox::empty();
    let (_, look, hand) = questions(&mem);
    let mut h = host(&mem);
    key(&mut h, '3');
    h.app.choose(1);
    key(&mut h, 'n');
    assert_eq!(mem.browser_answers(), vec![(look, Answer::Deny)]);
    assert_eq!(h.app.status().unwrap().0, "Said no; the assistant was told.");
    // a hand-over has Cancel as NotNow, not Deny: "no" opens it instead of guessing
    h.tick(1000);
    h.app.choose(1);
    assert_eq!(h.app.approval_rows()[1].call_id, hand);
    key(&mut h, 'n');
    assert_eq!(mem.browser_answers().len(), 1);
    assert!(has_text(&h.record(), "Your turn: enter the code"));
    // a question answered elsewhere is reported in words
    mem.change_questions(|q| q.clear());
    key(&mut h, '1');
    h.tick(2000);
    assert!(h.app.approval_rows().iter().all(|a| a.call_id != hand));
}

#[test]
fn the_tools_for_what_only_the_person_answers_never_take_or_give_a_value_and_never_answer() {
    let mem = MemInbox::empty();
    let (sid, look, _) = questions(&mem);
    let mut h = host(&mem);
    let list = call(&mut h, "inbox_questions_list", "{}").unwrap();
    assert!(list.contains(&format!("{sid}: secret wanted (password) for SFTP password for the NAS, vault name svc.nas")) && list.contains("Allow / Allow for this visit / Deny"), "{list}");
    // opening the private form is free and shows it on the person's screen; a value offered to the tool is refused
    for k in ["value", "secret", "password"] {
        assert_eq!(call(&mut h, "inbox_secret_open", &format!("{{\"id\":\"{sid}\",\"{k}\":\"hunter2\"}}")).unwrap_err(), "The secret is typed by the person in the private form, never given to a tool.");
    }
    assert!(!h.app.in_form());
    assert!(call(&mut h, "inbox_secret_open", &format!("{{\"id\":\"{sid}\"}}")).unwrap().contains("they type the value there"));
    assert!(h.app.in_form() && mem.vault().is_empty());
    assert!(!h.record().to_text().contains("hunter2"));
    press(&mut h, UiKey::Esc);
    assert!(call(&mut h, "inbox_browser_open", &format!("{{\"id\":\"{look}\"}}")).unwrap().contains("only they answer it"));
    assert!(mem.browser_answers().is_empty(), "opening answers nothing");
    // there is no tool that answers a browser question or stores a secret
    assert!(!tool_specs().iter().any(|t| t.name.contains("browser_answer") || t.name.contains("secret_answer") || t.name.contains("secret_set")));
    // cancelling is the one that changes something, and it asks
    assert!(tool_specs().iter().find(|t| t.name == "inbox_secret_cancel").is_some_and(|t| t.ask));
    assert!(call(&mut h, "inbox_secret_open", "{\"id\":\"nope\"}").is_err() && call(&mut h, "inbox_browser_open", "{\"id\":\"nope\"}").is_err());
    // cancelling through the tool tells the assistant no and writes the line
    let mut h2 = host(&mem);
    assert_eq!(call(&mut h2, "inbox_secret_cancel", &format!("{{\"id\":\"{sid}\"}}")).unwrap(), "Cancelled; the assistant was told you chose not to.");
}

#[test]
fn the_secret_and_question_screens_fit_every_size_and_text_size_and_the_form_scrolls_nothing_it_does_not_show() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["secret", "question"] {
                    let mem = MemInbox::empty();
                    questions(&mem);
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    h.app.goto(Page::Approvals);
                    if screen == "secret" {
                        key(&mut h, 'y');
                    } else {
                        h.app.choose(1);
                        press(&mut h, UiKey::Enter);
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        // KI-1300: the SDK form taller than the pane registers the controls of its scrolled-out fields at text 3x (not this app)
                        if screen == "secret" && scale > 1.0 {
                            continue;
                        }
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                    }
                }
            }
        }
    }
}

#[test]
fn the_picture_secret_and_question_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        let mem = MemInbox::empty();
        let n = mem.add_note_at(Kind::Info, "Motion at the door", "front camera", "cameras", None, DEMO_NOW - 5);
        mem.set_picture(&n, grey(32, 24, 120));
        golden(&dir, "picture", name, &host_look(&mem, Look::default(), w, hh).record().to_text());
        let mem = MemInbox::empty();
        questions(&mem);
        let mut h = host_look(&mem, Look::default(), w, hh);
        h.app.goto(Page::Approvals);
        golden(&dir, "asked", name, &h.record().to_text());
        key(&mut h, 'y');
        golden(&dir, "secret", name, &h.record().to_text());
        press(&mut h, UiKey::Esc);
        h.app.choose(1);
        press(&mut h, UiKey::Enter);
        golden(&dir, "question", name, &h.record().to_text());
    }
}

#[test]
fn the_material_skins_draw_the_secret_form_and_the_question_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::shipped;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let mem = MemInbox::empty();
        questions(&mem);
        let mut h = host_look(&mem, look, 800, 480);
        h.app.goto(Page::Approvals);
        key(&mut h, 'y');
        golden(&dir, &format!("secret-{key_name}"), "800x480", &h.record().to_text());
        press(&mut h, UiKey::Esc);
        h.app.choose(1);
        press(&mut h, UiKey::Enter);
        golden(&dir, &format!("question-{key_name}"), "800x480", &h.record().to_text());
    }
}

#[test]
fn a_long_list_of_questions_and_secrets_scrolls_by_wheel_trackpad_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemInbox::empty();
    for i in 0..40 {
        mem.add_secret_request(&format!("svc.k{i}"), &format!("key {i}"), "api_key");
    }
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.app.goto(Page::Approvals);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the questions", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

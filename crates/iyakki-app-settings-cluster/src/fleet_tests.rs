//! The Fleet panel on the in-memory port: the head lines and the rows (members, requests, our own requests, work received and sent), every change shown
//! on a card first and run only when it is confirmed, the forms checked before the card, who may change anything, an unreadable service, and the page at
//! five sizes at both text sizes and under a finger.

use super::kit_tests::*;
use crate::fleet::FleetPanel;
use crate::ports::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<FleetPanel>>;

fn fleet() -> (MemFleet, H) {
    let m = MemFleet::new();
    m.set_view(MemFleet::workshop());
    let h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

/// Answer the open card with its confirming button (a card that is dangerous starts on Cancel).
fn confirm(h: &mut H, danger: bool) {
    assert!(h.app.p.asking(), "no card is open");
    if danger {
        press(h, UiKey::Right);
    }
    press(h, UiKey::Enter);
}

fn choose(h: &mut H, row: usize) {
    for _ in 0..row {
        press(h, UiKey::Down);
    }
}

#[test]
fn the_panel_is_an_administrator_page_with_the_six_tools_of_the_old_page_and_the_old_names() {
    let m = MemFleet::new();
    let p = FleetPanel::new(Box::new(m.clone()));
    assert_eq!((p.id(), p.port(), p.title().as_str()), ("fleet", "FleetPort", "Fleet (experimental)"));
    assert_eq!(p.aliases(), ["pair", "pairgroup"]);
    assert!(p.gate().admin_only && !p.gate().hidden_in_cloud);
    assert!(p.keywords().contains("heartbeat") && p.keywords().contains("experimental"));
    let t = p.tool_specs();
    assert_eq!(t.iter().map(|x| (x.name.as_str(), x.ask)).collect::<Vec<_>>(), [("fleet_status", false), ("fleet_work", false), ("fleet_pair", true), ("fleet_assign", true), ("fleet_receive", true), ("fleet_leave", true)]);
    assert_eq!(p.summary().unwrap(), "0 fleets, 0 members");
    m.set_view(MemFleet::workshop());
    assert_eq!(p.summary().unwrap(), "1 fleet, 2 members");
}

#[test]
fn the_page_shows_this_computer_the_join_code_the_members_with_their_numbers_and_the_work() {
    let (_m, mut h) = fleet();
    let l = h.record();
    assert!(has_text(&l, "fingerprint AB12 CD34; listening on port 7671."));
    assert!(has_text(&l, "ask me each time"));
    assert!(has_text(&l, "Plain, for the local network.") && has_text(&l, "Off. A member that cannot be reached directly needs it."));
    assert!(has_text(&l, "Join code 123456789") && has_text(&l, "540 s left. It works once."));
    assert!(has_text(&l, "workshop \u{b7} AB12 CD34 \u{b7} administrator") && has_text(&l, "this computer"));
    assert!(has_text(&l, "workshop \u{b7} EF56 7890 \u{b7} member \u{b7} over TLS \u{b7} disk 40%, load 0.3"));
    assert!(has_text(&l, "tablet asks to join workshop") && has_text(&l, "approve only if the other computer shows the same"));
    assert!(has_text(&l, "Our request to 192.168.1.30:7671"));
    assert!(has_text(&l, "Work from laptop: Run the tests") && has_text(&l, "Sent to laptop: Build the docs"));
    tap(&mut h, "laptop");
    assert_eq!(h.app.p.selected(), 1, "a tap chooses a row");
}

#[test]
fn an_empty_page_says_how_to_start_and_an_unreadable_service_says_why() {
    let m = MemFleet::new();
    let mut h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    assert!(has_text(&h.record(), "No fleet yet. Create one here, or join one."));
    m.set_error(Some("The fleet service is busy: try again in a moment."));
    let l = h.record();
    assert!(has_text(&l, "The fleet service is busy") && !has_text(&l, "No fleet yet"));
    key(&mut h, 'o');
    assert!(status(&h).contains("The fleet service is busy"));
    assert!(m.acts().is_empty());
}

#[test]
fn creating_a_fleet_asks_for_two_names_then_shows_a_card_and_only_the_answer_runs_it() {
    let (m, mut h) = fleet();
    key(&mut h, 'c');
    fill(&mut h, &[F::T("garage"), F::T("desk")]);
    assert!(h.app.p.asking() && !h.app.p.form_open());
    assert!(h.app.p.question().unwrap().contains("Create the fleet garage? This computer becomes its administrator"));
    assert!(m.acts().is_empty(), "nothing before the answer");
    press(&mut h, UiKey::Esc);
    assert!(m.acts().is_empty() && !h.app.p.asking());
    key(&mut h, 'c');
    fill(&mut h, &[F::T("garage"), F::T("desk")]);
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Create("garage".into(), "desk".into())]);
    assert!(status(&h).contains("Created the fleet garage."));
    // a missing name keeps the form open
    key(&mut h, 'c');
    fill(&mut h, &[F::T("garage"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Give the fleet and this computer a name."));
}

#[test]
fn joining_takes_an_address_a_code_and_a_name_and_the_card_says_who_must_approve() {
    let (m, mut h) = fleet();
    key(&mut h, 'j');
    fill(&mut h, &[F::T("192.168.1.20:7671"), F::T("123456789"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Give the address, the code and a name for this computer."));
    fill(&mut h, &[F::T("desk")]);
    assert!(h.app.p.question().unwrap().contains("Ask 192.168.1.20:7671 to let this computer join its fleet? An administrator there must approve, then you accept."));
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Join("192.168.1.20:7671".into(), "123456789".into(), "desk".into())]);
    assert_eq!(m.audit_log(), vec![("fleet.act".to_string(), "Join".to_string())], "the audit names the action, never the code or the address");
}

#[test]
fn a_request_to_join_is_approved_or_refused_after_a_card_that_shows_its_fingerprint() {
    let (m, mut h) = fleet();
    choose(&mut h, 2);
    key(&mut h, 'y');
    assert!(h.app.p.question().unwrap().contains("tablet asks to join workshop") && h.app.p.question().unwrap().contains("fingerprint 1111 2222"));
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Approve("r1".into())]);
    key(&mut h, 'n');
    confirm(&mut h, true);
    assert_eq!(m.acts()[1], FleetAct::Refuse("r1".into()));
    // Enter is the same as y
    press(&mut h, UiKey::Enter);
    assert!(h.app.p.asking());
}

#[test]
fn an_offer_of_a_fleet_we_asked_to_join_and_work_sent_to_us_are_answered_with_yes_or_no() {
    let (m, mut h) = fleet();
    choose(&mut h, 3);
    key(&mut h, 'y');
    assert!(h.app.p.question().unwrap().contains("The fleet garage offers to take you in. Join?"));
    confirm(&mut h, false);
    key(&mut h, 'n');
    confirm(&mut h, true);
    choose(&mut h, 1);
    key(&mut h, 'y');
    assert!(h.app.p.question().unwrap().contains("Running it as a task on this computer is not built yet"));
    confirm(&mut h, false);
    key(&mut h, 'n');
    confirm(&mut h, true);
    assert_eq!(m.acts(), vec![FleetAct::Accept("p1".into()), FleetAct::Drop("p1".into()), FleetAct::Decide("i1".into(), true), FleetAct::Decide("i1".into(), false)]);
    // a row that is only a record answers nothing
    choose(&mut h, 1);
    key(&mut h, 'y');
    key(&mut h, 'n');
    assert!(!h.app.p.asking() && m.acts().len() == 4);
}

#[test]
fn removing_a_member_trust_and_administrator_ask_and_the_own_row_means_leave() {
    let (m, mut h) = fleet();
    key(&mut h, 'x');
    assert!(h.app.p.question().unwrap().contains("Leave this fleet?"));
    confirm(&mut h, true);
    key(&mut h, 't');
    assert!(status(&h).contains("Choose another member to trust."));
    choose(&mut h, 1);
    key(&mut h, 'x');
    assert!(h.app.p.question().unwrap().contains("Remove laptop? The group key changes"));
    confirm(&mut h, true);
    key(&mut h, 't');
    assert!(h.app.p.question().unwrap().contains("Accept work from laptop without asking"));
    confirm(&mut h, false);
    key(&mut h, 'A');
    assert!(h.app.p.question().unwrap().contains("Make laptop  an administrator?"));
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Leave("f1".into()), FleetAct::Remove("f1".into(), "m2".into()), FleetAct::Trust("f1".into(), "m2".into(), true), FleetAct::Admin("f1".into(), "m2".into(), true)]);
    choose(&mut h, 4);
    key(&mut h, 'x');
    assert!(status(&h).contains("Choose a member to remove."));
}

#[test]
fn the_accept_work_setting_cycles_and_the_channel_and_the_relay_switch_after_a_card() {
    let (m, mut h) = fleet();
    key(&mut h, 'm');
    assert!(h.app.p.question().unwrap().contains("change to \"accept no work\""));
    confirm(&mut h, false);
    key(&mut h, 'T');
    assert!(h.app.p.question().unwrap().contains("use TLS with this computer's certificate"));
    confirm(&mut h, false);
    key(&mut h, 'u');
    assert!(h.app.p.question().unwrap().contains("Messages stay signed and sealed with the group key"));
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Mode("never".into()), FleetAct::Tls(true), FleetAct::Relay(true)]);
    let mut v = MemFleet::workshop();
    v.accept = "never".into();
    v.accept_label = "accept no work".into();
    v.tls = true;
    v.relay = "relay://abc".into();
    m.set_view(v);
    key(&mut h, 'm');
    assert!(h.app.p.question().unwrap().contains("accept work from trusted members"));
    confirm(&mut h, false);
    key(&mut h, 'T');
    assert!(h.app.p.question().unwrap().contains("plain again"));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'u');
    assert!(h.app.p.question().unwrap().contains("Switch the relay off?"));
    press(&mut h, UiKey::Esc);
    assert!(has_text(&h.record(), "On, this computer is reached at relay://abc."));
}

#[test]
fn an_address_is_asked_for_a_member_other_than_this_computer_and_the_card_hides_the_pinned_fingerprint() {
    let (m, mut h) = fleet();
    key(&mut h, 'a');
    assert!(!h.app.p.form_open() && status(&h).contains("Choose another member."));
    choose(&mut h, 1);
    key(&mut h, 'a');
    fill(&mut h, &[F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("Give the address."));
    fill(&mut h, &[F::T("tls://10.0.0.2:7671#abcdef")]);
    let q = h.app.p.question().unwrap();
    assert!(q.contains("Reach that member at tls://10.0.0.2:7671?") && !q.contains("abcdef"), "{q}");
    confirm(&mut h, false);
    assert_eq!(m.acts(), vec![FleetAct::Address("f1".into(), "m2".into(), "tls://10.0.0.2:7671#abcdef".into())]);
}

#[test]
fn a_join_code_integrate_finalize_and_leave_need_a_fleet() {
    let (m, mut h) = fleet();
    key(&mut h, 'o');
    assert!(h.app.p.question().unwrap().contains("one-time join code (ten minutes)"));
    confirm(&mut h, false);
    key(&mut h, 'i');
    assert!(h.app.p.question().unwrap().contains("integration branch of the open project"));
    confirm(&mut h, false);
    key(&mut h, 'f');
    confirm(&mut h, false);
    key(&mut h, 'l');
    confirm(&mut h, true);
    assert_eq!(m.acts(), vec![FleetAct::Offer("f1".into()), FleetAct::Integrate("f1".into(), true), FleetAct::Finalize("f1".into()), FleetAct::Leave("f1".into())]);
    let empty = MemFleet::new();
    let mut h2 = host(FleetPanel::new(Box::new(empty.clone())), TALL);
    key(&mut h2, 'o');
    assert!(status(&h2).contains("This computer is in no fleet yet. Create one first."));
    key(&mut h2, 'i');
    assert!(status(&h2).contains("This computer is in no fleet."));
    assert!(empty.acts().is_empty());
}

#[test]
fn a_refusal_of_the_service_is_shown_after_the_card_and_look_again_says_so() {
    let (m, mut h) = fleet();
    m.refuse_next("The other computer did not answer.");
    key(&mut h, 'o');
    confirm(&mut h, false);
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("The other computer did not answer."));
    key(&mut h, 'r');
    assert!(status(&h).contains("Looked again."));
    m.set_busy(Some("The fleet service is busy."));
    key(&mut h, 'o');
    confirm(&mut h, false);
    assert!(status(&h).contains("The fleet service is busy."));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_even_after_a_card_was_opened() {
    let (m, mut h) = fleet();
    key(&mut h, 'o');
    m.set_admin(false);
    confirm(&mut h, false);
    assert!(status(&h).contains("Only an administrator can change the fleet.") && m.acts().is_empty());
    for c in ['c', 'j', 'o', 'm', 'T', 'u', 'a', 'i', 'f', 'l', 'y', 'n', 'x', 't', 'A'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only an administrator can change the fleet."), "{c}");
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(m.acts().is_empty());
}

#[test]
fn the_page_draws_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = || {
        let m = MemFleet::new();
        m.set_view(MemFleet::workshop());
        FleetPanel::new(Box::new(m))
    };
    at_every_size(&make, &["Create fleet", "Join code", "Look again"], Some('c'));
    touchable(&make);
}

// F-SDK-1282, test-phase 2026-12-04 (lane test-sdk3): the Fleet page says how many rows it does not draw, in the error colour, and says nothing when
// every row is drawn.
fn text_colour(l: &iyakki_ui_sdk::list::DisplayList, part: &str) -> Option<[u8; 4]> {
    l.ops.iter().find_map(|o| match o {
        iyakki_ui_sdk::list::Op::Text { color, text, .. } | iyakki_ui_sdk::list::Op::TextEx { color, text, .. } if text.contains(part) => Some(*color),
        _ => None,
    })
}

fn fleet_of(n: usize) -> (MemFleet, H) {
    let mut v = MemFleet::workshop();
    v.offers.clear();
    v.requests.clear();
    v.pending.clear();
    v.inbox.clear();
    v.outbox.clear();
    v.fleets[0].members = (0..n).map(|i| Member { id: format!("m{i}"), name: format!("box{i:03}"), fingerprint: format!("FP{i:03}"), state: "up".into(), ..Member::default() }).collect();
    let m = MemFleet::new();
    m.set_view(v);
    let h = host(FleetPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

#[test]
fn a_fleet_with_more_rows_than_the_page_draws_says_how_many_are_not_shown_in_the_error_colour_and_80_rows_say_nothing() {
    let (_m, mut h) = fleet_of(85);
    let l = h.record();
    assert!(has_text(&l, "box000"), "the first row is drawn");
    assert!(!has_text(&l, "box080"), "the 81st row is not drawn");
    assert!(has_text(&l, "5 rows not shown"), "the cut-off is said, not silent: {:?}", l.texts());
    assert_eq!(text_colour(&l, "5 rows not shown"), Some(iyakki_ui_sdk::look::Look::default().theme.err), "in the error colour, as the row promises");
    let (_m, mut h) = fleet_of(80);
    let l = h.record();
    assert!(has_text(&l, "box079"), "all 80 are drawn");
    assert!(!has_text(&l, "not shown"), "no cut-off line when nothing is cut off");
}

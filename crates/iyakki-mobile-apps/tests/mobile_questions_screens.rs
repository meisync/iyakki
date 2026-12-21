//! F-MOB-195 and F-MOB-197 (written before the code; red, then green): the phone's QUESTIONS and AGENTS screens as an SDK app at phone width,
//! driven by real taps and typed text over fake computers (the serving side of this crate over `MemAgents`; every call goes through the wire).
//! The notice's Reply shares the screens' outbox, so a reply sent once from either is not sent again from the other.
use iyakki_mobile_apps::inbox::{notice_reply, Outbox, Role};
use iyakki_mobile_apps::questions_app::{MemQuestionsNet, QuestionsApp, ID};
use iyakki_mobile_apps::scope::{Scope, ScopeSet};
use iyakki_ui_sdk::agentinbox::{AgentRun, MemAgents};
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::canvas::Role as HitRole;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use std::cell::RefCell;
use std::rc::Rc;

fn run(id: &str, state: &str, card: bool) -> AgentRun {
    AgentRun { id: id.into(), workspace: "shop".into(), title: format!("t-{id}"), kind: "task".into(), state: state.into(), card: card.then(|| ("card-1".into(), "SECRET CARD WORDS".into())), last_activity: 5, ..AgentRun::default() }
}

fn net(scopes: ScopeSet) -> MemQuestionsNet {
    let mut n = MemQuestionsNet::new(scopes);
    let mut kitchen = MemAgents::new();
    kitchen.set(vec![run("task-1", "needs you", false), run("task-2", "needs approval", true)], 10);
    let mut study = MemAgents::new();
    study.set(vec![run("task-9", "needs you", false), run("task-8", "blocked", false), run("task-7", "running", false)], 10);
    n.add("Kitchen", Role::Master, kitchen);
    n.add("Study", Role::Slave, study);
    n
}

fn host_at(n: MemQuestionsNet, w: u32, h: u32, out: Rc<RefCell<Outbox>>) -> Host<QuestionsApp<MemQuestionsNet>> {
    let mut hst = Host::new(QuestionsApp::new(n, out), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    hst.touch = true;
    hst.resize(w as f32, h as f32);
    hst
}

type H = Host<QuestionsApp<MemQuestionsNet>>;

fn phone(n: MemQuestionsNet) -> H {
    host_at(n, 360, 740, Rc::new(RefCell::new(Outbox::default())))
}

fn hits(l: &DisplayList, role: HitRole) -> Vec<(String, Rect)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == role).then(|| (h.name.clone(), *r)) } else { None }).collect()
}

fn text(h: &mut H) -> String {
    h.record().ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect::<Vec<_>>().join(" ")
}

fn tap(h: &mut H, name: &str) {
    let l = h.record();
    let mut all = hits(&l, HitRole::Button);
    all.extend(hits(&l, HitRole::ListItem));
    all.extend(hits(&l, HitRole::Field));
    let (_, r) = all.into_iter().find(|b| b.0 == name || b.0.starts_with(name)).unwrap_or_else(|| panic!("no control {name}: {}", text(h)));
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Down, 0);
    h.mouse(r.x + r.w / 2.0, r.y + r.h / 2.0, Phase::Up, 0);
}

fn type_in(h: &mut H, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn settle(h: &mut H) {
    for _ in 0..3 {
        h.event(&UiEvent::Tick);
        h.record();
    }
}

#[test]
fn the_questions_list_names_the_computer_and_its_role_and_only_counts_what_the_machine_answers() {
    let mut h = phone(net(ScopeSet::phone_default()));
    settle(&mut h);
    let l = h.record();
    let rows: Vec<String> = hits(&l, HitRole::ListItem).into_iter().map(|r| r.0).collect();
    assert_eq!(rows, vec!["Kitchen (master) · shop: t-task-1", "Study (slave) · shop: t-task-9"], "only questions can be pressed");
    let t = text(&mut h);
    assert!(t.contains("4 waiting for you, 2 only at the computer"), "{t}");
    assert!(t.contains("Only at the computer: Kitchen (master) · shop: t-task-2") && t.contains("Only at the computer: Study (slave) · shop: t-task-8"), "{t}");
    assert!(!t.contains("SECRET CARD WORDS"), "no card words on the phone");
}

#[test]
fn a_reply_is_typed_sent_once_and_the_screen_goes_back_with_a_sentence() {
    let mut h = phone(net(ScopeSet::phone_default()));
    settle(&mut h);
    tap(&mut h, "Kitchen (master) · shop: t-task-1");
    assert!(h.app.wants_keyboard());
    assert!(text(&mut h).contains("Your reply"));
    tap(&mut h, "Send");
    assert!(text(&mut h).contains("Write the reply first."), "an empty reply sends nothing");
    assert!(h.app.net().sent().is_empty());
    tap(&mut h, "Your reply");
    type_in(&mut h, "blue please");
    tap(&mut h, "Send");
    tap(&mut h, "Send");
    assert_eq!(h.app.net().sent().len(), 1, "a double tap sends once");
    assert_eq!((h.app.net().sent()[0].name.as_str(), h.app.net().sent()[0].args.clone()), ("agents.tell", vec!["task-1".to_string(), "blue please".to_string()]));
    settle(&mut h);
    assert!(!h.app.wants_keyboard());
    assert!(text(&mut h).contains("Sent to Kitchen."), "{}", text(&mut h));
}

#[test]
fn a_computer_that_refuses_the_reply_is_heard_in_its_own_words_and_the_reply_can_be_sent_again() {
    let mut h = phone(net(ScopeSet::none().with(Scope::WorkRead)));
    settle(&mut h);
    tap(&mut h, "Study (slave)");
    tap(&mut h, "Your reply");
    type_in(&mut h, "go on");
    tap(&mut h, "Send");
    settle(&mut h);
    assert!(text(&mut h).contains("This phone may not write to agents on this computer."), "{}", text(&mut h));
    assert!(h.app.wants_keyboard(), "still on the reply screen with the words kept");
    tap(&mut h, "Send");
    settle(&mut h);
    assert_eq!(h.app.net().sent().len(), 2);
}

#[test]
fn the_agents_screen_lists_the_agents_of_every_computer_and_asks_one_from_a_feature() {
    let mut h = phone(net(ScopeSet::phone_default()));
    settle(&mut h);
    tap(&mut h, "Agents");
    let rows: Vec<String> = hits(&h.record(), HitRole::ListItem).into_iter().map(|r| r.0).collect();
    assert!(rows.contains(&"Study (slave) · t-task-9".to_string()) && rows.contains(&"Kitchen (master) · t-task-1".to_string()), "{rows:?}");
    assert!(rows.iter().position(|r| r == "Study (slave) · t-task-9") < rows.iter().position(|r| r == "Study (slave) · t-task-7"), "waiting first");
    tap(&mut h, "Study (slave) · t-task-7");
    assert!(h.app.wants_keyboard());
    tap(&mut h, "Feature (optional)");
    type_in(&mut h, "xyz");
    tap(&mut h, "Your question");
    type_in(&mut h, "Why is it slow?");
    tap(&mut h, "Send");
    assert!(text(&mut h).contains("That is not a feature id like F-MOB-190."));
    assert!(h.app.net().sent().is_empty());
    tap(&mut h, "Feature (optional)");
    for _ in 0..3 {
        h.event(&UiEvent::Key(UiKey::Backspace));
    }
    type_in(&mut h, "F-MOB-190");
    tap(&mut h, "Send");
    settle(&mut h);
    let sent = h.app.net().sent();
    assert_eq!((sent.len(), sent[0].args.clone()), (1, vec!["task-7".to_string(), "About F-MOB-190: Why is it slow?".to_string()]));
}

#[test]
fn a_reply_from_a_notice_and_one_from_the_screen_share_the_outbox_so_it_is_sent_once() {
    let out = Rc::new(RefCell::new(Outbox::default()));
    let mut h = host_at(net(ScopeSet::phone_default()), 360, 740, out.clone());
    settle(&mut h);
    let call = notice_reply(&out, "Kitchen", "task-1", "question", "from the notice").unwrap().expect("the first reply is sent");
    assert_eq!(call.args, vec!["task-1".to_string(), "from the notice".to_string()]);
    assert!(notice_reply(&out, "Kitchen", "task-1", "question", "from the notice").unwrap().is_none(), "a second notice tap sends nothing");
    tap(&mut h, "Kitchen (master) · shop: t-task-1");
    tap(&mut h, "Your reply");
    type_in(&mut h, "again");
    tap(&mut h, "Send");
    assert!(h.app.net().sent().is_empty(), "the screen does not send what a notice is already sending");
    assert!(text(&mut h).contains("already being sent"));
    out.borrow_mut().settled(call.id, true);
    tap(&mut h, "Send");
    assert_eq!(h.app.net().sent().len(), 1);
    // and the other way: a card of the machine has no notice reply
    assert!(notice_reply(&out, "Kitchen", "task-2", "approval", "yes").is_err());
}

#[test]
fn every_control_stays_inside_the_pane_in_portrait_and_landscape() {
    for (w, hh) in [(360u32, 740u32), (740, 360)] {
        let mut h = host_at(net(ScopeSet::phone_default()), w, hh, Rc::new(RefCell::new(Outbox::default())));
        settle(&mut h);
        for step in 0..3 {
            if step == 1 {
                tap(&mut h, "Agents");
            }
            if step == 2 {
                tap(&mut h, "Study (slave) · t-task-9");
            }
            let l = h.record();
            for role in [HitRole::Button, HitRole::ListItem, HitRole::Field] {
                for (n, r) in hits(&l, role) {
                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w as f32 + 0.5 && r.bottom() <= hh as f32 + 0.5, "{n} at {r:?} leaves {w}x{hh} on step {step}");
                }
            }
        }
    }
}

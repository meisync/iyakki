//! The restart card after sign-in (F-IDE-83), written before `shell_restart_card.rs`: work an older boot left running is said once on the home
//! screen as one inbox line pointing at the AI IDE, with the cause the core read; a clean start says nothing.

use super::tests::*;
use super::*;
use iyakki_agent_api::LedgerCard;
use iyakki_shared::featureledger_auto::{record_start, StartInfo};

fn card(feature: &str, cause: &str) -> LedgerCard {
    LedgerCard { feature: feature.into(), title: format!("{feature} title"), agent: "claude-code".into(), cause: cause.into(), how: "continues its own session".into() }
}

#[test]
fn the_words_name_the_cause_the_count_and_the_titles_and_a_clean_start_has_none() {
    assert!(restart_notice(&[]).is_none());
    let (t, b) = restart_notice(&[card("F-1", "update")]).unwrap();
    assert!(t.contains("update") && t.contains("1 piece of work"), "{t}");
    assert!(b.contains("F-1 title") && b.contains("AI IDE"), "{b}");
    let (t, b) = restart_notice(&[card("F-1", "crash or power cut"), card("F-2", "crash or power cut")]).unwrap();
    assert!(t.contains("crash or power cut") && t.contains("2 pieces of work"), "{t}");
    assert!(b.contains("F-1 title") && b.contains("F-2 title"));
    // many: the line stays short and says how many more
    let many: Vec<LedgerCard> = (0..9).map(|i| card(&format!("F-{i}"), "reboot")).collect();
    let (_, b) = restart_notice(&many).unwrap();
    assert!(b.contains("and 6 more"), "{b}");
}

#[test]
fn signing_in_after_a_restart_leaves_one_inbox_line_for_the_interrupted_work_and_only_one() {
    let (mut sh, _) = shell_with_users("restart-card");
    // the ledger of root holds a task that ran under an older boot
    let data = sh.env.data_dir().to_path_buf();
    let store = iyakki_agent::featuretools::open_person_ledger(&data, "root").unwrap();
    record_start(&*store, &StartInfo { feature: "F-R-1".into(), title: "the interrupted job".into(), summary: "s".into(), branch: "b/r".into(), base: None, agent_kind: "claude-code".into(), model: None, session: Some("s".into()), boot: "an-older-boot".into() }, 10).unwrap();
    login(&mut sh, "root", "rootpass12");
    let lines = |sh: &Shell| sh.services_for_demo().inbox().list("root").into_iter().filter(|n| n.title.contains("interrupted")).collect::<Vec<_>>();
    let l = lines(&sh);
    assert_eq!(l.len(), 1, "{l:?}");
    assert_eq!(l[0].link.as_ref().map(|x| x.app.as_str()), Some("ide"), "the line opens the AI IDE");
    assert!(l[0].body.contains("the interrupted job"));
    // another person, with nothing interrupted, gets no line
    sh.sign_out();
    login(&mut sh, "alice", "alicepass1");
    assert!(sh.services_for_demo().inbox().list("alice").iter().all(|n| !n.title.contains("interrupted")));
}

//! The ledger: the record format on disk, replay, torn tails, snapshots, and a master that restarts or hands over.

mod common;
use common::*;
use iyakki_work_model::*;

/// A master that has seen a bit of everything.
fn busy_master() -> (Master, LeaseGrant, LeaseGrant) {
    let mut m = master();
    join(&mut m, "a", 2, 0);
    join(&mut m, "b", 2, 0);
    m.host_trust(&hid("a"), Trust::Trusted, 0).unwrap();
    m.assign(WorkSpec::simple("w1"), 1).unwrap();
    m.assign(WorkSpec::simple("w2").after("w1", EdgeKind::Required), 1).unwrap();
    let mut v = WorkSpec::simple("v1");
    v.verify = Verify::Rerun;
    m.assign(v, 1).unwrap();
    m.plan_propose(Plan { id: PlanId::new("p1"), title: "t".into(), items: vec![WorkSpec::simple("p1a"), WorkSpec::simple("p1b").after("p1a", EdgeKind::OnFailure)] }, 2).unwrap();
    m.plan_accept(&PlanId::new("p1"), 2).unwrap();
    let ga = want(&mut m, "a", 2, 3);
    for g in &ga {
        start(&mut m, "a", g, 3);
    }
    send(&mut m, "a", HostMsg::Progress { work: ga[0].work.clone(), fence: ga[0].fence, host_seq: 1, text: "compiling".into(), pct: 40, cost_cents: 3, tokens: 100 }, 4);
    send(&mut m, "a", HostMsg::NeedsApproval { work: ga[1].work.clone(), fence: ga[1].fence, card: Card { id: "c".into(), summary: "push".into() } }, 4);
    m.suggest(Suggestion { id: "s".into(), about: wid("w1"), text: "hint".into() }, 4).unwrap();
    m.pause(&wid("p1a"), true, 5).unwrap();
    m.set_quiet(true, 5);
    let gb = want(&mut m, "b", 1, 6);
    assert!(gb.is_empty(), "quiet");
    m.set_quiet(false, 6);
    (m, ga[0].clone(), ga[1].clone())
}

#[test]
fn the_ledger_round_trips_through_its_text_form_and_replays_to_the_same_state() {
    let (m, _, _) = busy_master();
    let text = ledger::encode(m.ledger());
    assert!(text.starts_with("{\"ledger\":\"iyakki-work\",\"v\":1}\n"));
    assert!(text.ends_with('\n'));
    let d = ledger::decode(&text).unwrap();
    assert!(!d.torn_tail);
    assert_eq!(d.records, m.ledger());
    assert_eq!(d.next_index, m.ledger().len() as u64);
    assert_eq!(&State::replay(&d.records).unwrap(), m.state());
    // every line after the header is: index, checksum, one JSON object
    let line = text.lines().nth(1).unwrap();
    let parts: Vec<&str> = line.splitn(3, ' ').collect();
    assert_eq!(parts[0], "0");
    assert_eq!(parts[1].len(), 8);
    assert!(parts[2].starts_with('{') && parts[2].contains("\"rec\":\"master_started\""));
    // appending one record at a time gives the same bytes as writing them all
    let mut by_line = ledger::header();
    for (i, r) in m.ledger().iter().enumerate() {
        by_line.push_str(&ledger::encode_record(i as u64, r));
    }
    assert_eq!(by_line, text);
}

#[test]
fn a_torn_last_line_is_dropped_and_flagged_but_damage_in_the_middle_is_refused() {
    let (m, _, _) = busy_master();
    let text = ledger::encode(m.ledger());
    let n = m.ledger().len();
    // the power went while the last record was being written: every cut point inside the last line
    let last_start = text[..text.len() - 1].rfind('\n').unwrap() + 1;
    for cut in last_start + 1..text.len() {
        let d = ledger::decode(&text[..cut]).unwrap_or_else(|e| panic!("cut at {cut}: {e}"));
        if cut == text.len() - 1 {
            // only the line break is missing: the record is whole and its checksum proves it
            assert_eq!(d.records.len(), n);
        } else {
            assert!(d.torn_tail, "cut at {cut}");
            assert_eq!(d.records.len(), n - 1);
            assert_eq!(d.next_index, n as u64 - 1);
        }
    }
    // one flipped character in the middle: refused, with the line number
    let mid = text.len() / 2;
    let mut bad = text.clone().into_bytes();
    bad[mid] = if bad[mid] == b'x' { b'y' } else { b'x' };
    let e = ledger::decode(&String::from_utf8(bad).unwrap()).unwrap_err();
    assert_eq!(e.code, ErrorCode::Corrupt);
    assert!(e.words.contains("line"), "{}", e.words);
    // a missing line in the middle (the indexes skip): refused
    let lines: Vec<&str> = text.lines().collect();
    let gap = [&lines[..3], &lines[4..]].concat().join("\n") + "\n";
    assert_eq!(ledger::decode(&gap).unwrap_err().code, ErrorCode::Corrupt);
    // not a ledger, an empty file, and a ledger from a newer program
    assert_eq!(ledger::decode("hello\n").unwrap_err().code, ErrorCode::Corrupt);
    assert_eq!(ledger::decode("").unwrap().records.len(), 0);
    assert_eq!(ledger::decode("{\"ledger\":\"iyakki-work\",\"v\":2}\n").unwrap_err().code, ErrorCode::NewerSchema);
    // a header alone is an empty ledger
    assert_eq!(ledger::decode(&ledger::header()).unwrap().next_index, 0);
}

#[test]
fn a_snapshot_and_its_tail_replay_to_the_same_state_as_the_whole_history() {
    let (mut m, ga, _) = busy_master();
    let whole_len = m.ledger().len();
    m.compact();
    assert_eq!(m.ledger().len(), 1, "the history became one snapshot record");
    assert!(whole_len > 10);
    let snap_state = m.state().clone();
    assert_eq!(&State::replay(m.ledger()).unwrap(), &snap_state);
    // life goes on after the snapshot
    assert_eq!(complete(&mut m, "a", &ga, result(1), 7), Some(Verdict::Accepted));
    m.assign(WorkSpec::simple("late"), 8).unwrap();
    let text = ledger::encode(m.ledger());
    let d = ledger::decode(&text).unwrap();
    assert_eq!(&State::replay(&d.records).unwrap(), m.state());
    assert_eq!(state_of(&m, "w2"), ItemState::Queued, "the dependent woke up after the snapshot");
}

#[test]
fn a_restarted_master_keeps_its_leases_and_the_hosts_never_notice() {
    let (m, ga, gcard) = busy_master();
    let text = ledger::encode(m.ledger());
    let term = m.state().term;
    let before = m.state().clone();
    drop(m);
    // long after: the lease timers of the old process are gone, the new process arms them afresh
    let later = 10_000;
    let mut m = Master::recover(Config::default(), ledger::decode(&text).unwrap().records, later).unwrap();
    assert_eq!(m.state().term, term, "a restart is not a new term");
    assert_eq!(m.state().items, before.items);
    assert!(m.tick(later + 1).iter().all(|(_, x)| !matches!(x, MasterMsg::Revoke { .. })));
    assert_eq!(state_of(&m, &ga.work.0), ItemState::Running, "the lease did not run out while the master was away");
    let outs = renew(&mut m, "a", &[&ga, &gcard], later + 2);
    assert!(matches!(&outs[0].1, MasterMsg::RenewAck { live, stale, .. } if live.len() == 2 && stale.is_empty()));
    assert_eq!(state_of(&m, &gcard.work.0), ItemState::NeedsApproval, "the card still waits");
    assert_eq!(complete(&mut m, "a", &ga, result(1), later + 3), Some(Verdict::Accepted));
    // new leases get larger fences than any before the restart
    m.pause(&wid("p1a"), false, later + 4).unwrap();
    let g = want(&mut m, "b", 2, later + 5);
    assert!(!g.is_empty());
    assert!(g.iter().all(|x| x.fence > ga.fence && x.fence > gcard.fence));
    // but a host that stays away after the restart does lose its lease, by the new timer
    let ttl = m.config().lease_ttl;
    send(&mut m, "b", HostMsg::Renew { leases: vec![] }, later + ttl + 10);
    m.tick(later + ttl + 10);
    assert_ne!(state_of(&m, &gcard.work.0), ItemState::NeedsApproval);
}

#[test]
fn a_restart_at_any_point_of_a_run_gives_the_state_the_ledger_says() {
    // cut the ledger of a busy run after every record: the replay of each prefix must load, and loading then replaying again is stable
    let (m, _, _) = busy_master();
    let recs = m.ledger().to_vec();
    for cut in 1..=recs.len() {
        let st = State::replay(&recs[..cut]).unwrap_or_else(|e| panic!("prefix {cut}: {e}"));
        let m2 = Master::recover(Config::default(), recs[..cut].to_vec(), 100).unwrap();
        // the recovered master wrote one record of its own (it started); without it the state is the prefix's
        assert_eq!(m2.ledger().len(), cut + 1);
        assert_eq!(m2.state().items, st.items, "prefix {cut}");
        assert_eq!(&State::replay(m2.ledger()).unwrap(), m2.state(), "prefix {cut}");
    }
    assert_eq!(State::replay(&[]).unwrap_err().code, ErrorCode::Corrupt, "an empty ledger has no master to restart");
}

#[test]
fn one_master_per_fleet_a_hand_over_raises_the_term_and_the_old_master_steps_down() {
    let (mut old, ga, _) = busy_master();
    let text = ledger::encode(old.ledger());
    // the hand-over: the new master starts from the old one's ledger with the next term
    let mut new = Master::take_over(Config::default(), ledger::decode(&text).unwrap().records, 50).unwrap();
    assert_eq!(new.state().term, old.state().term + 1);
    // a host that has heard the new master speaks its term; the old master sees it and steps down
    let msg = FromHost { term: new.state().term, host: hid("a"), msg: HostMsg::Complete { work: ga.work.clone(), fence: ga.fence, result: result(1) } };
    let outs = old.handle(msg.clone(), 51);
    assert!(matches!(&outs[0].1, MasterMsg::Refused { error, .. } if error.code == ErrorCode::Deposed), "{outs:?}");
    assert_eq!(old.state().role, Role::Deposed { by: new.state().term });
    assert_ne!(state_of(&old, &ga.work.0), ItemState::Succeeded, "the old master accepted nothing");
    // deposed means: no leases, no accepts, no assigns; reads still work
    assert_eq!(old.assign(WorkSpec::simple("x"), 52).unwrap_err().code, ErrorCode::Deposed);
    assert!(leases(&send(&mut old, "b", HostMsg::WantWork { free_slots: 1, caps: caps(2) }, 52)).is_empty());
    assert!(old.status(&ga.work).is_ok());
    assert!(old.tick(10_000).is_empty(), "a deposed master's timers do nothing");
    // the new master honours the lease the old one gave (same ledger), and its own leases outrank every old fence
    assert_eq!(verdict(&new.handle(msg, 53)), Some(Verdict::Accepted));
    let g = want(&mut new, "b", 2, 54);
    assert!(g.iter().all(|x| x.fence.term == new.state().term && x.fence > ga.fence));
    // a message that still carries the old term is served (the host learns the new term from the answer)
    let outs = new.handle(FromHost { term: 1, host: hid("b"), msg: HostMsg::Renew { leases: vec![] } }, 55);
    assert_eq!(outs[0].1.term(), Some(new.state().term));
    // a deposed master stays deposed across its own restart
    let again = Master::recover(Config::default(), old.ledger().to_vec(), 60).unwrap();
    assert!(matches!(again.state().role, Role::Deposed { .. }));
}

#[test]
fn a_checksum_is_read_in_lower_case_hex_only_and_nothing_else_is_taken_for_it() {
    let (m, _, _) = busy_master();
    let text = ledger::encode(m.ledger());
    assert!(ledger::decode(&text).is_ok());
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    assert!(lines.len() > 4);
    // a record in the middle whose checksum has a letter: write it in upper case (the same number, not the same text)
    let li = (1..lines.len() - 1).find(|&i| lines[i].splitn(3, ' ').nth(1).is_some_and(|c| c.chars().any(|ch| ch.is_ascii_lowercase()))).expect("a checksum with a letter");
    let mut parts = lines[li].splitn(3, ' ');
    let (i, c, rest) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let mut upper = lines.clone().into_iter().map(str::to_string).collect::<Vec<_>>();
    upper[li] = format!("{i} {} {rest}", c.to_uppercase());
    let e = ledger::decode(&upper.concat()).unwrap_err();
    assert!(e.to_string().contains("damaged at line") && e.to_string().contains("checksum"), "{e}");
    // a sign in front of seven digits is a number to the standard parser too
    let n: u32 = u32::from_str_radix(c, 16).unwrap();
    let signed = format!("+{:07x}", n & 0x0fff_ffff);
    if signed.len() == 8 && u32::from_str_radix(&signed, 16).ok() == Some(n) {
        let mut plus = lines.clone().into_iter().map(str::to_string).collect::<Vec<_>>();
        plus[li] = format!("{i} {signed} {rest}");
        assert!(ledger::decode(&plus.concat()).is_err(), "a plus sign is not a digit");
    }
    // the last line is different: damage there is a torn write, dropped and reported, never taken as it is
    let mut last = lines.clone().into_iter().map(str::to_string).collect::<Vec<_>>();
    let k = lines.len() - 1;
    let mut p = lines[k].splitn(3, ' ');
    let (i2, c2, r2) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap());
    last[k] = format!("{i2} {} {r2}", c2.to_uppercase());
    if c2 != c2.to_uppercase() {
        let d = ledger::decode(&last.concat()).unwrap();
        assert!(d.torn_tail, "an upper-case checksum on the last line is a damaged line, dropped and reported");
    }
}

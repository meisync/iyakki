use super::resume::*;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-resume-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn st(s: &'static str) -> impl Fn(&str) -> Option<String> {
    move |_| Some(s.to_string())
}

#[test]
fn a_ticket_is_256_random_bits_and_only_its_hash_is_written_down() {
    let d = dir("hash");
    let a = issue(&d, "ann", "d1", "stamp1", NOW).unwrap();
    let b = issue(&d, "ann", "d2", "stamp1", NOW).unwrap();
    assert_eq!(a.ticket.len(), 64);
    assert_ne!(a.ticket, b.ticket);
    let file = std::fs::read_to_string(d.join("client/resume.json")).unwrap();
    assert!(!file.contains(&a.ticket) && !file.contains(&b.ticket), "the ticket itself is never stored on the computer");
    assert_eq!(std::fs::metadata(d.join("client/resume.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(a.until, NOW + 14 * DAY, "14 days by default");
}

#[test]
fn a_ticket_resumes_once_and_rotates_each_time() {
    let d = dir("rotate");
    let t0 = issue(&d, "ann", "d1", "s", NOW).unwrap().ticket;
    let r1 = redeem(&d, "d1", &t0, &st("s"), NOW + DAY).unwrap();
    assert_eq!(r1.person, "ann");
    assert_ne!(r1.ticket, t0, "a new ticket comes with every resume");
    let r2 = redeem(&d, "d1", &r1.ticket, &st("s"), NOW + 2 * DAY).unwrap();
    assert_eq!(r2.until, NOW + 16 * DAY, "sliding: 14 days from the last use");
}

#[test]
fn an_old_ticket_used_again_is_a_replay_and_ends_the_whole_chain() {
    let d = dir("replay");
    let t0 = issue(&d, "ann", "d1", "s", NOW).unwrap().ticket;
    let r1 = redeem(&d, "d1", &t0, &st("s"), NOW + 10).unwrap();
    assert_eq!(redeem(&d, "d1", &t0, &st("s"), NOW + 20).unwrap_err(), ResumeError::Replayed);
    assert!(info(&d, "d1", NOW + 21).is_none(), "the thief or the copy cost the person the ticket: the password is asked");
    assert_eq!(redeem(&d, "d1", &r1.ticket, &st("s"), NOW + 30).unwrap_err(), ResumeError::Unknown);
}

#[test]
fn a_ticket_is_bound_to_its_device() {
    let d = dir("bound");
    let t = issue(&d, "ann", "d1", "s", NOW).unwrap().ticket;
    issue(&d, "ann", "d2", "s", NOW).unwrap();
    assert_eq!(redeem(&d, "d2", &t, &st("s"), NOW + 1).unwrap_err(), ResumeError::Unknown, "another device's ticket does not open this one");
    assert_eq!(redeem(&d, "d3", &t, &st("s"), NOW + 1).unwrap_err(), ResumeError::Unknown);
    assert!(redeem(&d, "d1", &t, &st("s"), NOW + 1).is_ok(), "the failed tries did not spend it");
}

#[test]
fn a_ticket_expires_after_14_days_and_never_lives_past_30() {
    let d = dir("expire");
    let t = issue(&d, "ann", "d1", "s", NOW).unwrap().ticket;
    assert_eq!(redeem(&d, "d1", &t, &st("s"), NOW + 14 * DAY).unwrap_err(), ResumeError::Expired);
    // use it every 10 days: it slides, but the chain ends 30 days after the password sign-in
    let first = issue(&d, "ann", "d1", "s", NOW).unwrap();
    let (mut ticket, mut until) = (first.ticket, first.until);
    for k in 1..=2 {
        let r = redeem(&d, "d1", &ticket, &st("s"), NOW + k * 10 * DAY).unwrap();
        (ticket, until) = (r.ticket, r.until);
    }
    assert_eq!(until, NOW + 30 * DAY, "the hard maximum caps the sliding window");
    assert_eq!(redeem(&d, "d1", &ticket, &st("s"), NOW + 31 * DAY).unwrap_err(), ResumeError::Expired);
}

#[test]
fn an_administrator_may_shorten_it_and_zero_turns_it_off() {
    let d = dir("days");
    assert_eq!(days(&d), 14);
    set_days(&d, 3).unwrap();
    assert_eq!(issue(&d, "ann", "d1", "s", NOW).unwrap().until, NOW + 3 * DAY);
    assert!(set_days(&d, 31).is_err(), "never longer than the hard maximum");
    let t = issue(&d, "ann", "d1", "s", NOW).unwrap().ticket;
    set_days(&d, 1).unwrap();
    assert_eq!(redeem(&d, "d1", &t, &st("s"), NOW + 2 * DAY).unwrap_err(), ResumeError::Expired, "a shortened limit counts for tickets made before");
    set_days(&d, 0).unwrap();
    assert!(issue(&d, "ann", "d1", "s", NOW).is_err());
    assert_eq!(redeem(&d, "d1", &t, &st("s"), NOW).unwrap_err(), ResumeError::Off);
}

#[test]
fn a_password_change_ends_the_ticket() {
    let d = dir("stamp");
    let t = issue(&d, "ann", "d1", "old", NOW).unwrap().ticket;
    assert_eq!(redeem(&d, "d1", &t, &st("new"), NOW + 1).unwrap_err(), ResumeError::Changed);
    assert!(info(&d, "d1", NOW + 2).is_none());
}

#[test]
fn removing_a_device_signing_it_out_or_everywhere_revokes_its_tickets() {
    let d = dir("revoke");
    for dev in ["d1", "d2", "d3"] {
        issue(&d, "ann", dev, "s", NOW).unwrap();
    }
    issue(&d, "bob", "d4", "s", NOW).unwrap();
    assert!(forget_device(&d, "d1"));
    assert!(!forget_device(&d, "d1"), "nothing left to forget");
    assert!(info(&d, "d1", NOW).is_none() && info(&d, "d2", NOW).is_some());
    assert_eq!(forget_person(&d, "ann"), 2);
    assert_eq!(list(&d, NOW).len(), 1, "bob's stays");
    assert_eq!(forget_all(&d), 1);
    assert!(list(&d, NOW).is_empty());
}

#[test]
fn a_new_password_sign_in_replaces_the_ticket_of_that_person_and_device() {
    let d = dir("replace");
    let a = issue(&d, "ann", "d1", "s", NOW).unwrap();
    let b = issue(&d, "ann", "d1", "s", NOW + 5).unwrap();
    assert_eq!(list(&d, NOW).len(), 1);
    assert_eq!(redeem(&d, "d1", &a.ticket, &st("s"), NOW + 6).unwrap_err(), ResumeError::Unknown);
    assert!(redeem(&d, "d1", &b.ticket, &st("s"), NOW + 6).is_ok());
}

#[test]
fn info_shows_who_and_until_when_and_never_the_ticket() {
    let d = dir("info");
    let t = issue(&d, "ann", "d1", "s", NOW).unwrap();
    let i = info(&d, "d1", NOW + 1).unwrap();
    assert_eq!((i.person.as_str(), i.until), ("ann", NOW + 14 * DAY));
    assert!(!format!("{i:?}").contains(&t.ticket));
    assert!(info(&d, "d1", NOW + 15 * DAY).is_none(), "an expired one is not shown as signed in");
}

#[test]
fn a_sign_out_of_a_device_is_seen_by_its_open_sessions() {
    let d = dir("signout");
    let before = signout_mark(&d, "d1");
    sign_out_device(&d, "d1");
    assert_ne!(signout_mark(&d, "d1"), before);
    assert_eq!(signout_mark(&d, "d2"), signout_mark(&d, "d2"));
    let m = signout_mark(&d, "d2");
    sign_out_all(&d);
    assert_ne!(signout_mark(&d, "d2"), m, "everywhere reaches every device");
}

#[test]
fn revoking_a_device_ends_its_ticket() {
    let d = dir("devrevoke");
    let dev = super::enrol_device(&d, "Phone", &super::DeviceKey::from_seed([7; 32]).public_hex(), "ann", NOW).unwrap();
    issue(&d, "ann", &dev.id, "s", NOW).unwrap();
    assert!(info(&d, &dev.id, NOW).is_some());
    assert!(super::revoke_device(&d, &dev.id, NOW + 1).unwrap());
    assert!(info(&d, &dev.id, NOW + 1).is_none(), "the x on the device tile also ends staying signed in");
}

#[test]
fn a_date_for_the_list_is_day_month_name_year() {
    assert_eq!(date_words(NOW + 14 * DAY), "29 Jan 2027");
    assert_eq!(date_words(0), "1 Jan 1970");
}

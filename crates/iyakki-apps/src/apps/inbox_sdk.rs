//! INBOX on the UI SDK, the shell's side: the app's `InboxPort` over the same real port the usual INBOX screen uses (`inbox_port.rs`: the person's inbox store, the calendar for
//! reading due dates, the tool calls that wait for an answer, the audit log). The app is the crate `iyakki-app-inbox`; the tile that carries it is `sdk_apps::InboxTile`,
//! the person's choice under the id `inbox` (`display_sdk_apps_set` with app `inbox`); the usual screen (`inbox.rs` over `iyakki-tile-inbox`) stays the default.
//!
//! The port knows the signed-in person, so the app never names them. Opening the port groups an older file and drops what is past its keeping time (as opening the usual
//! screen does) and keeps the sentence that says so for the app's first frame. The secret requests (the value goes from the app's private form straight to the person's vault
//! and is not kept, logged or audited here) and the browser questions (the answer goes to the waiting tool, the flows and the audit log through the same calls as the usual
//! screen) are given to the app as the usual screen has them (F-SDK-1003); a note's small picture is decoded here, so the app holds no decoder (F-SDK-1002).

use iyakki_clock::Zone;
use iyakki_shared::inbox::TaskSort;
use iyakki_tile_api::calendar::parse_local;
use iyakki_tile_api::inbox::{Answer, ConsentRequest, PendingApproval, SecretRequest};
use iyakki_tile_inbox::InboxPort as TilePort;
use iyakki_ui_sdk::canvas::{Image, ImageFormat, MAX_IMAGE_BYTES};
use iyakki_ui_sdk::inbox::{InboxPort, Level, Notification, Priority, Status, Task, TaskPatch};

use super::inbox_port::CxPort;
use super::AppCx;

pub struct CoreInboxPort {
    cx: AppCx,
    notice: Option<String>,
}

impl CoreInboxPort {
    pub fn new(cx: &AppCx) -> CoreInboxPort {
        let p = CxPort(cx);
        let user = p.user();
        let _ = p.maintain(&user, iyakki_clock::now_unix());
        let notice = p.take_notice(&user);
        CoreInboxPort { cx: cx.clone(), notice }
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }
}

impl InboxPort for CoreInboxPort {
    fn now(&mut self) -> i64 {
        iyakki_clock::now_unix()
    }

    fn is_admin(&mut self) -> bool {
        CxPort(&self.cx).is_admin()
    }

    fn audit(&mut self, action: &str, subject: &str) {
        CxPort(&self.cx).audit(action, subject);
    }

    fn notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn notes(&mut self) -> Vec<Notification> {
        CxPort(&self.cx).list(&self.user())
    }

    fn mark_read(&mut self, id: &str, read: bool) -> Result<(), String> {
        CxPort(&self.cx).mark_read(&self.user(), id, read)
    }

    fn mark_all_read(&mut self) -> Result<usize, String> {
        CxPort(&self.cx).mark_all_read(&self.user())
    }

    fn flag(&mut self, id: &str, flagged: bool) -> Result<(), String> {
        CxPort(&self.cx).flag(&self.user(), id, flagged)
    }

    fn snooze(&mut self, id: &str, until: i64) -> Result<(), String> {
        CxPort(&self.cx).snooze(&self.user(), id, until)
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        CxPort(&self.cx).delete(&self.user(), id)
    }

    fn clear_read(&mut self) -> Result<usize, String> {
        CxPort(&self.cx).clear_read(&self.user())
    }

    fn level(&mut self, source: &str) -> Level {
        CxPort(&self.cx).level(&self.user(), source)
    }

    fn set_level(&mut self, source: &str, level: Level) -> Result<(), String> {
        CxPort(&self.cx).set_level(&self.user(), source, level)
    }

    fn tasks(&mut self) -> Vec<Task> {
        CxPort(&self.cx).tasks(&self.user(), TaskSort::Due)
    }

    fn parse_due(&mut self, text: &str) -> Result<Option<i64>, String> {
        let s = text.trim();
        if s.is_empty() {
            return Ok(None);
        }
        let p = CxPort(&self.cx);
        let (t, all_day) = parse_local(p.calendar().as_ref(), s)?;
        // a date alone means the end of that day, so a task due today is not late all day
        Ok(Some(if all_day { t + 86_399 } else { t }))
    }

    fn show_time(&mut self, t: i64) -> String {
        let l = Zone::system().local(t);
        format!("{:04}-{:02}-{:02} {:02}:{:02}", l.year, l.month, l.day, l.hour, l.minute)
    }

    fn add_task(&mut self, title: &str, notes: &str, due: Option<i64>, priority: Priority) -> Result<Task, String> {
        CxPort(&self.cx).add_task(&self.user(), title, notes, due, priority, "user", iyakki_clock::now_unix())
    }

    fn update_task(&mut self, id: &str, patch: TaskPatch) -> Result<Task, String> {
        CxPort(&self.cx).update_task(&self.user(), id, patch, iyakki_clock::now_unix())
    }

    fn move_task(&mut self, id: &str, status: Status) -> Result<Task, String> {
        CxPort(&self.cx).move_task(&self.user(), id, status, iyakki_clock::now_unix())
    }

    fn delete_task(&mut self, id: &str) -> Result<(), String> {
        CxPort(&self.cx).delete_task(&self.user(), id)
    }

    fn approvals(&mut self) -> Vec<PendingApproval> {
        CxPort(&self.cx).approvals(&self.user())
    }

    fn decide(&mut self, run_id: &str, call_id: &str, approve: bool) -> Result<PendingApproval, String> {
        CxPort(&self.cx).decide_approval(&self.user(), run_id, call_id, approve)
    }

    fn add_calendar_event(&mut self, title: &str, start: i64, notes: &str) -> Result<(), String> {
        let p = CxPort(&self.cx);
        let added = p.calendar().add_event(&self.user(), title, start, 60, false, iyakki_tile_api::calendar::Repeat::None, notes, "user", Some(10)).map(|_| ());
        added
    }

    fn trust_device(&mut self, id: &str) -> Result<(), String> {
        if CxPort(&self.cx).devwatch_trust(id) {
            Ok(())
        } else {
            Err("That device is not known to the device watch.".into())
        }
    }

    fn picture(&mut self, note_id: &str) -> Option<Image> {
        thumbnail(&CxPort(&self.cx).picture(&self.user(), note_id)?)
    }

    fn secret_requests(&mut self) -> Vec<SecretRequest> {
        CxPort(&self.cx).secret_pending(&self.user())
    }

    fn answer_secret(&mut self, id: &str, name: &str, value: &str) -> Result<String, String> {
        CxPort(&self.cx).answer_secret_request(&self.user(), id, name, value)
    }

    fn cancel_secret(&mut self, id: &str) -> Result<(), String> {
        CxPort(&self.cx).cancel_secret_request(&self.user(), id)
    }

    fn browser_questions(&mut self) -> Vec<ConsentRequest> {
        CxPort(&self.cx).consent_pending(&self.user())
    }

    fn answer_browser(&mut self, id: &str, answer: Answer) -> Result<(), String> {
        let p = CxPort(&self.cx);
        let r = p.consent_get(&self.user(), id).ok_or("That question is not waiting any more.")?;
        p.consent_answer(&r, answer)
    }
}

/// Decode a note's small JPEG into pixels the canvas draws; a picture bigger than the image limit is made smaller by whole steps (every second pixel, then every third ...).
fn thumbnail(jpeg: &[u8]) -> Option<Image> {
    let b = iyakki_web::jpeg::decode(jpeg).ok()?;
    let (w, h) = (usize::try_from(b.width).ok()?, usize::try_from(b.height).ok()?);
    if w == 0 || h == 0 || b.rgba.len() != w * h * 4 {
        return None;
    }
    let mut step = 1;
    while (w / step) * (h / step) * 4 > MAX_IMAGE_BYTES {
        step += 1;
    }
    let (nw, nh) = (w / step, h / step);
    let data: Vec<u8> = if step == 1 {
        b.rgba
    } else {
        (0..nh).flat_map(|y| (0..nw).flat_map(move |x| (0..4).map(move |k| (y, x, k)))).map(|(y, x, k)| b.rgba[((y * step) * w + x * step) * 4 + k]).collect()
    };
    Some(Image { format: ImageFormat::Rgba, width: u32::try_from(nw).ok()?, height: u32::try_from(nh).ok()?, seq: 1, data: std::sync::Arc::new(data) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::InboxTile;
    use crate::apps::App;
    use iyakki_ui_sdk::inbox::Kind;

    #[test]
    fn the_port_reads_and_changes_the_real_inbox_of_the_signed_in_person() {
        let cx = crate::apps::tests::cx_with_admin_store("inbox-sdk-port");
        let user = cx.session.user.clone();
        let now = iyakki_clock::now_unix();
        cx.inbox().add(&user, Kind::Warning, "disk almost full", "3 GB left", "system", None, now - 30).unwrap();
        let mut p = CoreInboxPort::new(&cx);
        let notes = p.notes();
        assert_eq!(notes.len(), 1);
        p.flag(&notes[0].id, true).unwrap();
        p.mark_read(&notes[0].id, true).unwrap();
        assert!(p.notes()[0].flagged && p.notes()[0].read);
        let due = p.parse_due("2031-01-05 09:30").unwrap().unwrap();
        assert_eq!(p.show_time(due), "2031-01-05 09:30");
        assert_eq!(p.parse_due("").unwrap(), None);
        assert!(p.parse_due("not a date").is_err());
        let t = p.add_task("Pay rent", "", Some(due), Priority::High).unwrap();
        assert_eq!(p.move_task(&t.id, Status::Doing).unwrap().status, Status::Doing);
        assert_eq!(p.tasks().len(), 1);
        p.delete_task(&t.id).unwrap();
        assert!(p.tasks().is_empty());
        // a note leads to an event of the person's calendar (F-SDK-1002)
        p.add_calendar_event("Dentist", due, "bring the card").unwrap();
        assert!(p.approvals().is_empty());
        assert!(p.decide("nope", "nope", true).is_err(), "a question that is not waiting is refused in words");
    }

    #[test]
    fn the_port_gives_the_secret_requests_and_the_browser_questions_and_refuses_what_is_not_waiting() {
        let cx = crate::apps::tests::cx_with_admin_store("inbox-sdk-asked");
        let mut p = CoreInboxPort::new(&cx);
        // nothing is waiting on a fresh machine: no request, no question, and an answer to nothing is refused in words (the value is not echoed)
        assert!(p.secret_requests().is_empty() && p.browser_questions().is_empty());
        let e = p.answer_secret("nope", "svc.x", "Sup3r-Secret!").unwrap_err();
        assert!(!e.contains("Sup3r-Secret!"), "{e}");
        assert!(p.cancel_secret("nope").is_err());
        assert_eq!(p.answer_browser("nope", Answer::Deny).unwrap_err(), "That question is not waiting any more.");
    }

    #[test]
    fn a_note_picture_that_is_not_a_jpeg_is_not_drawn_and_a_note_without_one_has_none() {
        assert!(thumbnail(b"not a picture").is_none() && thumbnail(&[]).is_none());
        assert!(thumbnail(&[0xFF, 0xD8, 0xFF, 0xD9]).is_none(), "a JPEG with no picture in it is refused, not drawn");
        let cx = crate::apps::tests::cx_with_admin_store("inbox-sdk-pic");
        let mut p = CoreInboxPort::new(&cx);
        assert!(p.picture("n1").is_none());
    }

    #[test]
    fn the_tile_opens_the_inbox_app_and_names_it_like_the_usual_screen() {
        let t = InboxTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Inbox", false));
    }
}

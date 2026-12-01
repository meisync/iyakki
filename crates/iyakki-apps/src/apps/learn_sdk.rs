//! LEARN on the UI SDK, the shell's side: the app's `LearnPort` over the same services the usual LEARN screen uses (`learn_port.rs`: the person's study files, the
//! calendar, the PDF export and the audit log), judged by the same code the chat's `study_*` and `quiz_*` tools use, so a plan made in the chat is in the app and a
//! session ticked in the app is seen by the chat. The app is the crate `iyakki-app-learn`; the tile that carries it is `sdk_apps::LearnTile`, the person's choice under
//! the id `learn` (`display_sdk_apps_set` with app `learn`); the usual screen (`learn.rs` over `iyakki-tile-learn`) stays the default and has the written lessons.

use iyakki_clock::{now_unix, Zone};
use iyakki_shared::studypdf::Item;
use iyakki_ui_sdk::learn::{Export, LearnPort, Plan, Quiz};

use super::AppCx;

pub struct CoreLearnPort {
    cx: AppCx,
}

impl CoreLearnPort {
    pub fn new(cx: &AppCx) -> CoreLearnPort {
        CoreLearnPort { cx: cx.clone() }
    }

    fn user(&self) -> String {
        self.cx.session.user.clone()
    }
}

impl LearnPort for CoreLearnPort {
    fn plans(&mut self) -> Vec<Plan> {
        self.cx.study().plans(&self.user())
    }

    fn quizzes(&mut self) -> Vec<Quiz> {
        self.cx.study().quizzes(&self.user())
    }

    fn record_attempt(&mut self, quiz: &str, picks: &[Option<usize>]) -> Result<(), String> {
        self.cx.study().record_attempt(&self.user(), quiz, picks, now_unix()).map(|_| ())
    }

    fn flag_question(&mut self, quiz: &str, q: usize, flagged: bool) -> Result<(), String> {
        self.cx.study().flag_question(&self.user(), quiz, q, flagged)
    }

    fn set_done(&mut self, plan: &str, n: usize, done: bool) -> Result<(), String> {
        self.cx.study().set_done(&self.user(), plan, n, done).map(|_| ())
    }

    fn delete_quiz(&mut self, id: &str) -> Result<(), String> {
        self.cx.study().delete_quiz(&self.user(), id).map(|_| ())
    }

    fn delete_plan(&mut self, id: &str) -> Result<(), String> {
        self.cx.study_calendar().delete_plan(&self.user(), id).map(|_| ())
    }

    fn to_calendar(&mut self, id: &str) -> Result<usize, String> {
        self.cx.study_calendar().to_calendar(&self.user(), id, &Zone::system())
    }

    fn calendar_remove(&mut self, id: &str) -> Result<usize, String> {
        self.cx.study_calendar().calendar_remove(&self.user(), id)
    }

    fn export_pdf(&mut self, item: &Export) -> Result<String, String> {
        let item = match item {
            Export::Plan(id) => Item::Plan(id.clone()),
            Export::Quiz { id, key } => Item::Quiz { id: id.clone(), key: *key },
        };
        let cx = &self.cx;
        let m = cx.b5().study_pdf_export(&cx.session.policy, &self.user(), cx.data_dir(), &item, true, None)?;
        cx.audit.record(&cx.session.user, "learn.pdf", &format!("{item:?}"));
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::LearnTile;
    use crate::apps::App;

    #[test]
    fn the_port_reads_the_persons_store_and_changes_it_by_the_chats_rules() {
        let cx = crate::apps::tests::cx_with_admin_store("learn-sdk-port");
        let mut p = CoreLearnPort::new(&cx);
        assert!(p.plans().is_empty() && p.quizzes().is_empty(), "a fresh account has nothing");
        // what is not there is refused in words, not silently
        assert!(p.set_done("nope", 1, true).is_err());
        assert!(p.delete_quiz("nope").is_err());
        assert!(p.flag_question("nope", 0, true).is_err());
        assert!(p.record_attempt("nope", &[]).is_err());
        assert!(p.export_pdf(&Export::Plan("nope".into())).is_err());
    }

    #[test]
    fn the_tile_opens_the_learn_app_and_names_it_like_the_usual_screen() {
        let t = LearnTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Learn", false));
    }
}

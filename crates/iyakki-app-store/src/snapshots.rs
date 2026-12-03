//! The data copies of an installed item (row F-SDK-1563): before an update the store copies the data the item keeps; the item's page lists those copies, and **Restore data** puts one
//! back. Nothing is put back without a question that names the copy, and what was there is kept beside it, never deleted (the port says where). The app only asks the port.

use iyakki_ui_sdk::store::DataSnapshot;

use super::*;

impl StoreApp {
    /// Read the copies of the open item's data (an item that keeps none, or a port that cannot say, shows none).
    pub(crate) fn load_snaps(&mut self, key: &str) {
        self.snaps = self.port.data_snapshots(key).unwrap_or_default();
    }

    /// Choose the copy to put back (a form with the copies as choices; the newest is first).
    pub fn open_restore(&mut self, key: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        self.load_snaps(key);
        if self.snaps.is_empty() {
            self.say(format!("{} has no copy of its data: the store takes one before an update when the item keeps data.", it.title), false);
            return;
        }
        let names: Vec<String> = self.snaps.iter().map(|s| format!("{}: {}", s.id, snap_line(s))).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let f = ModalForm::new(A_FORM, &format!("Put the data of {} back", it.title)).with_submit("Choose").with_note("Pick the copy to go back to. You are asked once more before anything changes, and what is there now is kept beside it.").choice("Copy", &refs, 0, "");
        self.form = Some((FormFor::RestoreData { key: key.into() }, f));
    }

    /// The question that names the copy.
    pub fn ask_restore(&mut self, key: &str, snapshot: &str) {
        let Some(it) = self.installed_item(key).cloned() else { return };
        if !self.snaps.iter().any(|s| s.id == snapshot) {
            self.load_snaps(key);
        }
        let Some(s) = self.snaps.iter().find(|s| s.id == snapshot).cloned() else {
            self.say(format!("{} has no data copy named {snapshot}.", it.title), false);
            return;
        };
        let text = format!("Put the data of {} back as it was in the copy {} ({})? What is there now is kept next to it in a folder named .rolled-back-{}, never deleted.", it.title, s.id, snap_line(&s), s.id);
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Put the data of {} back?", it.title), &text, "Put it back", true));
        self.confirm = Some(Ask::RestoreData { key: key.into(), snapshot: snapshot.into() });
    }

    pub(crate) fn restore_now(&mut self, key: &str, snapshot: &str) {
        match self.port.restore_data(key, snapshot) {
            Ok(m) => {
                self.load();
                self.load_snaps(key);
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The submit of the choice form: the copy chosen goes to the question.
    pub(crate) fn restore_chosen(&mut self, key: &str, form: &ModalForm) -> Result<String, String> {
        let id = self.snaps.get(form.choice_of(0)).map(|s| s.id.clone()).ok_or("There is no such copy.")?;
        self.ask_restore(key, &id);
        Ok(String::new())
    }

    /// The copies, drawn under the details of the item's page.
    pub(crate) fn draw_snaps(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32) -> f32 {
        if self.snaps.is_empty() {
            return y;
        }
        let mut y = heading(c, th, m, y, w, "Copies of its data");
        for s in &self.snaps {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{}: {}", s.id, snap_line(s)));
        }
        y
    }
}

fn snap_line(s: &DataSnapshot) -> String {
    format!("{} file{}, {}", s.files, if s.files == 1 { "" } else { "s" }, size_text(s.bytes))
}

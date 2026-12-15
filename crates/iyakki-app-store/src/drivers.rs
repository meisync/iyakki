//! The Drivers chip of the Installed page (row F-SDK-1563): "Drivers for this machine" as the core found them from the machine's product name and its devices, the state of each, and for
//! each one the way it is installed: from the built-in catalog (through the review), from a folder or a USB stick, or by extracting the camera firmware from the manufacturer's
//! driver file after its licence is accepted. A driver pack goes through the same review as any other package; nothing is installed without it. Remove asks first.

use iyakki_ui_sdk::store::{DriverFrom, DriverRow};
use iyakki_ui_sdk::storetile::{status_of_driver, tile_icon};

use super::*;

impl StoreApp {
    pub(crate) fn rebuild_drivers(&mut self) {
        let rows: Vec<Item> = self
            .drivers
            .rows
            .iter()
            .map(|r| {
                let detail = [r.status.clone(), if r.off { "off".to_string() } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                let sub = [r.availability.as_str(), r.summary.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                let it = Item::new(&r.id, &r.title).with_sub(&sub).with_detail(&detail).with_tile(tile_icon(&r.id, "driver", ""), status_of_driver(&r.status, r.installed));
                if r.can_install() {
                    it.with_buttons(&[r.install_label()])
                } else {
                    it
                }
            })
            .collect();
        self.drv_list.set_items(rows);
    }

    fn driver(&self, id: &str) -> Option<&DriverRow> {
        self.drivers.rows.iter().find(|r| r.id == id)
    }

    pub(crate) fn drivers_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.drv_list.pick.filter().is_empty() {
                    return Flow::Back;
                }
                self.drv_list.pick.set_filter("");
            }
            UiEvent::Action(a) if self.drv_list.owns(*a) => {
                self.drv_list.action(*a);
                if let Some((id, _)) = self.drv_list.take_button() {
                    self.install_driver(&id);
                }
                self.open_driver_activated();
            }
            UiEvent::Wheel(n) => {
                self.drv_list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                self.drv_list.gesture(g);
            }
            UiEvent::Text(t) => self.drv_list.text(t),
            UiEvent::Key(k) => {
                self.drv_list.key(*k);
                self.open_driver_activated();
            }
            _ => {}
        }
        Flow::Stay
    }

    fn open_driver_activated(&mut self) {
        if let Some(id) = self.drv_list.take_activated() {
            if self.driver(&id).is_some() {
                self.scroll.to_top();
                self.view = View::Driver(id);
            }
        }
    }

    pub(crate) fn draw_drivers_list(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, now_ms: u64) {
        let mut y = area.y;
        let machine = if self.drivers.machine.is_empty() { "this machine (no product name)".to_string() } else { self.drivers.machine.clone() };
        y = para(c, th, m, area.x, y, area.w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("Drivers for {machine}")) + m.gap(Space::Sm);
        if self.drivers.rows.is_empty() {
            para(c, th, m, area.x, y, area.w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "No driver pack applies to this machine.");
            return;
        }
        self.drv_list.clock_ms = now_ms;
        self.drv_list.draw(c, th, m, Rect::new(area.x, y, area.w, (area.y + area.h - y).max(0.0)));
    }

    // ---- one driver's page

    pub(crate) fn driver_buttons(&self, id: &str) -> Vec<Btn> {
        let mut v = Vec::new();
        let Some(r) = self.driver(id) else { return v };
        if r.can_install() {
            v.push(btn(r.install_label(), A_DRV_INSTALL, true, Some("i")));
        }
        if r.installed {
            v.push(Btn { danger: true, ..btn("Remove", A_DRV_REMOVE, false, Some("r")) });
        }
        v
    }

    pub(crate) fn driver_event(&mut self, ev: &UiEvent) -> Flow {
        let View::Driver(id) = self.view.clone() else { return Flow::Stay };
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => {
                self.go_browse();
                self.load();
            }
            UiEvent::Key(UiKey::Char('i')) | UiEvent::Action(A_DRV_INSTALL) => self.install_driver(&id),
            UiEvent::Key(UiKey::Char('r')) | UiEvent::Action(A_DRV_REMOVE) => self.ask_remove_driver(&id),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// Install the driver pack the way its row says: the review of the catalog's item, or a form for the folder or the manufacturer's file.
    pub fn install_driver(&mut self, id: &str) {
        let Some(r) = self.driver(id).cloned() else { return };
        if !r.can_install() {
            self.say(if r.installed { format!("{} is installed already.", r.title) } else { format!("{} is for information only: there is nothing to install.", r.title) }, false);
            return;
        }
        match r.from {
            DriverFrom::Catalog => match r.item {
                Some((kind, name)) => self.start_job(StoreJob::Review { kind, name, store: String::new() }, false),
                None => self.say("That driver pack is not in the built-in catalog.", false),
            },
            DriverFrom::Folder => {
                let f = ModalForm::new(A_FORM, &format!("{}: install from a folder or USB stick", r.title)).with_submit("Read the files").with_note("The folder with the driver's files. They are read and shown to you first.").path("Folder", "/mnt/", "/mnt/usb/firmware").required();
                self.form = Some((FormFor::DriverFolder { id: r.id }, f));
            }
            DriverFrom::File => {
                let f = ModalForm::new(A_FORM, "Extract the camera firmware from Apple's driver file")
                    .with_submit("Extract")
                    .with_note("The firmware is the manufacturer's: it is taken from the driver file you give, under the manufacturer's licence (read it under Why on the page of this driver).")
                    .path("File (AppleCameraInterface)", "/mnt/", "/mnt/usb/AppleCameraInterface")
                    .required()
                    .choice("Apple's licence", &["I do not accept", "I accept"], 0, "");
                self.form = Some((FormFor::DriverFile { id: r.id }, f));
            }
            DriverFrom::Info => {}
        }
    }

    fn ask_remove_driver(&mut self, id: &str) {
        let Some(r) = self.driver(id).cloned() else { return };
        if !r.installed {
            self.say(format!("{} is not installed.", r.title), false);
            return;
        }
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Remove {}?", r.title), &format!("Remove the driver pack \"{}\"? The hardware may stop working until it is installed again.", r.title), "Remove", true));
        self.confirm = Some(Ask::RemoveDriver { id: r.id });
    }

    pub(crate) fn remove_driver_now(&mut self, id: &str) {
        match self.port.remove_driver(id) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn draw_driver(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, id: &str) -> f32 {
        let Some(r) = self.driver(id).cloned() else { return 0.0 };
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        let small = m.size(TypeRole::Small);
        let mut x = 0.0;
        let parts: [(String, [u8; 4]); 2] = [(r.status.clone(), if r.installed { th.ok } else { th.accent }), (format!("  {}", r.availability), th.muted)];
        for (t, col) in &parts {
            let w = c.measure(small, t, TextStyle::Bold);
            c.text(x, y, small, *col, t, TextStyle::Bold);
            x += w;
        }
        y += m.leading(small) + gap;
        if !r.summary.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &r.summary) + gap;
        }
        if !r.detail.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &r.detail) + gap;
        }
        if r.off {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "This pack is installed but switched off.") + gap;
        }
        y = heading(c, th, m, y, view_w, "Why");
        for l in &r.why {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, l);
        }
        y + gap
    }
}

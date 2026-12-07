//! "Clone from address…" (the Git app, rows F-SDK-1560 and F-SDK-1561): a form for an address of any kind the port accepts (https, ssh://, scp-style
//! `git@host:path`, and a folder on this computer where the shell allows it), a card that says what the address was understood as, the folder it
//! will get, the key it will use (or that no key is set) and that the host key is shown first, then the job; afterwards a button opens the clone as an
//! AI IDE workspace. The port checks the address and the key ([`iyakki_ui_sdk::git::GitPort::address_plan`]) and runs the clone only after the yes;
//! this file is the screen and its keys. Nothing here parses an address or touches a machine.
//!
//! * The form: Address (required), Branch (empty: the default), Folder (empty: the name the address gives, followed as the address changes until the
//!   person types one), History (all of it, or only the latest version), Submodules (not cloned, cloned too). Enter reviews; Esc cancels.
//! * A refused address (`http://`, a password or token in it, a text that is not an address) is said on the form and nothing is sent.
//! * An SSH address without a key set for its host is refused with the Settings path in words.
//! * `C` opens the form from every screen of the app except the hosts' lists (there `C` clones the chosen repository of a host, as before).

use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::git::{AddressAsk, NetOp};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};

use super::net::{dialog_event, form_event};
use super::{GitApp, Modal, A_DLG};

/// The action ids of the buttons on the clones page and the form's own base.
pub(crate) const A_OPEN_WORKSPACE: u32 = 81;
pub(crate) const A_CLONE_ADDRESS: u32 = 82;
pub(crate) const A_ADDR_FORM: u32 = 860;

/// The form's fields by number.
const F_ADDRESS: usize = 0;
const F_BRANCH: usize = 1;
const F_FOLDER: usize = 2;
const F_HISTORY: usize = 3;
const F_SUBMODULES: usize = 4;

/// The form of "Clone from address…".
pub(crate) fn address_form() -> ModalForm {
    ModalForm::new(A_ADDR_FORM, "Clone from address")
        .with_note("Paste the address as the host shows it. Nothing is copied until you say yes.")
        .with_submit("Review")
        .with_enter_submits()
        .text("Address", "", "https://host/owner/repo.git or git@host:owner/repo.git")
        .required()
        .text("Branch", "", "empty: the default branch")
        .text("Folder", "", "empty: the name the address gives")
        .choice("History", &["All of it", "Only the latest version"], 0, "")
        .choice("Submodules", &["Not cloned", "Cloned too"], 0, "")
}

/// What the form asks for. The folder is left empty until the person typed one, so the port names it from the address.
fn ask_of(f: &ModalForm, folder_touched: bool) -> AddressAsk {
    AddressAsk {
        url: f.value(F_ADDRESS),
        branch: f.value(F_BRANCH),
        depth: u32::from(f.choice_of(F_HISTORY) == 1),
        folder: if folder_touched { f.value(F_FOLDER) } else { String::new() },
        submodules: f.choice_of(F_SUBMODULES) == 1,
    }
}

impl GitApp {
    /// "C" or the button: opens the form, unless a job runs.
    pub(crate) fn open_clone_address(&mut self) {
        if self.job.active {
            return self.say("Something is still running here; wait for it to finish.", false);
        }
        self.status = None;
        self.filter_focus = false;
        self.modal = Modal::CloneAddress(Box::new(address_form()), false);
    }

    /// Asks the port what the address is after each change of it: the hint of the address, and the folder it would take (while the person has not
    /// typed one). A refusal or a missing key is said on the form.
    fn address_preview(&mut self, f: &mut ModalForm, touched: bool) {
        let ask = ask_of(f, touched);
        if ask.url.trim().is_empty() {
            f.set_error(None);
            f.set_hint(F_ADDRESS, "Paste an address to see what it is.");
            return;
        }
        match self.port.address_plan(&ask) {
            Ok(p) => {
                f.set_hint(F_ADDRESS, &format!("Understood as {}{}.", p.kind, if p.host.is_empty() { String::new() } else { format!(", host {}", p.host) }));
                f.set_error(if p.key_ok { None } else { Some(p.key.as_str()) });
                if !touched {
                    f.set_value(F_FOLDER, &p.folder);
                }
            }
            Err(e) => {
                f.set_hint(F_ADDRESS, "");
                f.set_error(Some(&e));
            }
        }
    }

    /// The answer to the form: typing previews the address, Enter reviews it, Esc cancels.
    pub(crate) fn address_form_event(&mut self, mut f: Box<ModalForm>, touched: bool, ev: &UiEvent) {
        match form_event(&mut f, ev) {
            FormEvent::Cancel => self.say("Cancelled. Nothing was copied.", true),
            FormEvent::Submit => self.review_address(f, touched),
            FormEvent::Changed(i) => {
                let touched = touched || i == F_FOLDER;
                if i == F_ADDRESS || i == F_FOLDER {
                    self.address_preview(&mut f, touched);
                }
                self.modal = Modal::CloneAddress(f, touched);
            }
            _ => self.modal = Modal::CloneAddress(f, touched),
        }
    }

    /// Enter on the form: the port's card for the address, or the sentence that stops it (the form stays open with the words on it).
    fn review_address(&mut self, mut f: Box<ModalForm>, touched: bool) {
        let ask = ask_of(&f, touched);
        match self.port.address_plan(&ask) {
            Ok(p) if !p.key_ok => {
                f.set_error(Some(&p.key));
                self.modal = Modal::CloneAddress(f, touched);
            }
            Ok(p) => {
                let d = Dialog::confirm(A_DLG, "Clone from this address?", &p.lines.join("\n"), "Clone", false);
                self.modal = Modal::CloneAddressAsk(Box::new(d), NetOp::CloneAddress(ask), p.folder);
            }
            Err(e) => {
                f.set_error(Some(&e));
                self.modal = Modal::CloneAddress(f, touched);
            }
        }
    }

    /// The card: Clone starts the job (the host key question comes from the job, before anything is copied); Cancel changes nothing.
    pub(crate) fn address_ask_event(&mut self, mut d: Box<Dialog>, op: NetOp, folder: String, ev: &UiEvent) {
        match dialog_event(&mut d, ev) {
            DialogEvent::Button(1) => self.start_address(op, folder),
            DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Cancelled. Nothing was copied.", true),
            DialogEvent::None => self.modal = Modal::CloneAddressAsk(d, op, folder),
        }
    }

    fn start_address(&mut self, op: NetOp, folder: String) {
        match self.start_job_now("", &op) {
            Ok(()) => self.cloned = Some(folder),
            Err(e) => self.say(&e, false),
        }
    }

    /// F-SDK-7900: "Open in the AI IDE" on the page of an open clone's other actions (the top row has no room: a wrapped bar pushed the tabs out of the
    /// pane at 360x740 with text x3): registers that clone (named by the clone, never typed) through the same port call as the button after a clone from
    /// an address; the port says whether it is one already. To remove: delete this, its row in `open_more` and its arm in `do_more` (net.rs).
    pub(crate) fn open_current_as_workspace(&mut self) {
        let Some(name) = self.open.as_ref().map(|o| o.name.clone()) else { return };
        match self.port.open_as_workspace(&name) {
            Ok(m) => self.say(&m, true),
            Err(e) => self.say(&e, false),
        }
    }

    /// The button after a clone from an address: registers the folder the clone made as an AI IDE workspace (the port's rules).
    pub(crate) fn open_cloned_as_workspace(&mut self) {
        let Some(folder) = self.cloned.clone() else { return };
        match self.port.open_as_workspace(&folder) {
            Ok(m) => {
                self.cloned = None;
                self.say(&m, true);
            }
            Err(e) => self.say(&e, false),
        }
    }
}

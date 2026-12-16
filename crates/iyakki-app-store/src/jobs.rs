//! The work STORE runs off the drawing thread (rows F-SDK-1085, KI-1721): a catalog read, a package download, an update. The port starts it on its own thread and the app takes the answer on
//! its heartbeat, so the screen goes on drawing and the person sees what it is doing ("Reading store.example.org: 120 KB so far") and can press Cancel. A job that only reads can be
//! cancelled and changes nothing; an update that is being applied cannot be stopped half-way (the port puts the old version back by itself if the new one fails), and the Cancel button
//! is left out for it. While a job runs, everything but Cancel and Esc waits.
//!
//! The key check of a store added by address (KI-1722) is a job too: the store's catalog is read, and the page that follows shows its name, who signed it and the key's fingerprint; the
//! store is added only on "The fingerprints match: add this store", with the key pinned.

use iyakki_ui_sdk::store::{JobResult, StoreProbe};

use super::*;

/// The job that runs now and what to do with its answer.
pub(crate) struct Running {
    pub job: StoreJob,
    /// The review is opened from an item's page (Cancel goes back there).
    pub from_detail: bool,
    /// The name the person typed with the address of a store they are adding.
    pub name: String,
}

impl StoreApp {
    /// Start a job. The port answers at once when it can (the in-memory port does); otherwise the answer is taken on the heartbeat.
    pub(crate) fn start_job(&mut self, job: StoreJob, from_detail: bool) {
        if self.running.is_some() {
            self.say("Wait for the current job to finish.", false);
            return;
        }
        match self.port.job_start(job.clone()) {
            Err(e) => self.say(e, false),
            Ok(()) => {
                self.msg = None;
                self.running = Some(Running { job, from_detail, name: std::mem::take(&mut self.probe_name) });
                self.job_line = self.port.job_status();
                self.poll_job();
            }
        }
    }

    /// Take the answer of the running job when it is there.
    pub(crate) fn poll_job(&mut self) {
        if self.running.is_none() {
            return;
        }
        match self.port.job_poll() {
            Some(res) => {
                if let Some(run) = self.running.take() {
                    self.job_line = None;
                    self.finish_job(run, res);
                }
            }
            None => self.job_line = self.port.job_status(),
        }
    }

    fn finish_job(&mut self, run: Running, res: JobResult) {
        match (run.job.clone(), res) {
            (StoreJob::Refresh, JobResult::Text(r)) => {
                // a catalog that could not be reached still leaves the others read: look again either way
                self.load();
                match r {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
            }
            (StoreJob::Review { .. } | StoreJob::ReviewFile { .. } | StoreJob::ReviewDriverFolder { .. } | StoreJob::ReviewDriverFile { .. }, JobResult::Review(r)) => match r {
                Ok(card) => {
                    self.scroll.to_top();
                    self.view = View::Review(Box::new(card), run.from_detail);
                }
                Err(e) => self.say(e, false),
            },
            (StoreJob::PlanUpdate { .. }, JobResult::Plan(r)) => match r {
                Ok(card) => {
                    self.scroll.to_top();
                    self.view = View::Update(Box::new(card));
                }
                Err(e) => self.say(e, false),
            },
            (StoreJob::ApplyUpdate { key }, JobResult::Text(r)) => {
                self.back_to_item(&key);
                self.load();
                match r {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(format!("Not updated: {e}"), false),
                }
            }
            (StoreJob::UpdateAll, JobResult::Text(r)) => {
                self.load();
                match r {
                    Ok(m) => self.say(m, true),
                    Err(e) => self.say(e, false),
                }
            }
            (StoreJob::Probe { .. }, JobResult::Probe(r)) => match r {
                Ok(p) => {
                    self.scroll.to_top();
                    self.view = View::Probe(Box::new(p), run.name);
                }
                Err(e) => self.say(e, false),
            },
            _ => self.say("The answer did not fit what was asked. Nothing was changed.", false),
        }
    }

    /// The person pressed Cancel (or Esc) on a job that only reads.
    pub fn cancel_job(&mut self) {
        match self.port.job_cancel() {
            Ok(m) => {
                self.running = None;
                self.job_line = None;
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// While a job runs only Cancel and Esc act; the rest waits (the port would refuse a second job in words anyway).
    pub(crate) fn job_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_JOB_CANCEL) => self.cancel_job(),
            _ => {}
        }
        Flow::Stay
    }

    /// The work line under the head: what the job is, what it did last, and Cancel when stopping is safe. Returns the next `y`.
    pub(crate) fn draw_job_banner(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, at: (f32, f32, f32)) -> f32 {
        let (x, mut y, width) = at;
        let Some(run) = &self.running else { return y };
        let status = self.job_line.clone().unwrap_or_else(|| iyakki_ui_sdk::store::JobStatus { label: run.job.label().into(), line: String::new(), can_cancel: run.job.cancellable() });
        let cap = m.size(TypeRole::Small);
        let text = if status.line.is_empty() { format!("{}…", status.label) } else { format!("{}… {}", status.label, status.line) };
        let top = y;
        for row in wrap(c, cap, TextStyle::Regular, &text, width).iter().take(MESSAGE_LINES) {
            c.text(x, y, cap, th.accent, row, TextStyle::Regular);
            y += m.leading(cap);
        }
        c.hit(Rect::new(x, top, width, (y - top).max(m.min_target())), Hit::new(0, "Working", Role::Text).with_value(text));
        y += m.gap(Space::Sm);
        if status.can_cancel {
            let spec = ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Cancel", A_JOB_CANCEL, false) };
            y = widgets::button_flow(c, th, m, Rect::new(x, y, width, 0.0), &neutral(&[spec])).bottom + m.gap(Space::Md);
        } else {
            y = para(c, th, m, x, y, width, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "This change cannot be stopped half-way: if the new version fails its check the old one is put back.") + m.gap(Space::Sm);
        }
        y
    }

    // ---- the key check of a store added by address

    pub(crate) fn probe_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('n')) | UiEvent::Action(A_CANCEL | A_BACK) => {
                self.go_browse();
                self.say("The store was not added.", true);
            }
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Action(A_PIN_PROBE) => self.confirm_probe(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// The person compared the fingerprints and said they match: the store is added with its key pinned. The port checks the fingerprint against the key it read.
    pub fn confirm_probe(&mut self) {
        let View::Probe(p, name) = &self.view else { return };
        let (fingerprint, name) = (p.fingerprint.clone(), name.clone());
        match self.port.pin_probe(&name, &fingerprint) {
            Ok(m) => {
                self.go_browse();
                self.load();
                self.say(m, true);
            }
            Err(e) => {
                self.go_browse();
                self.say(e, false);
            }
        }
    }

    pub(crate) fn draw_probe(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, p: &StoreProbe) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, "Nothing is added yet. Compare the key's fingerprint below with the one the store's owner gave you (on their page, in a message, on paper). Add the store only if they are the same.") + gap;
        y = heading(c, th, m, y, view_w, "The store");
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Bold, &p.name);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &p.address);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{} item{}, list number {}", p.entries, if p.entries == 1 { "" } else { "s" }, p.serial));
        y = heading(c, th, m, y + gap, view_w, "Who vouches for it");
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, &p.trust);
        y = heading(c, th, m, y + gap, view_w, "The key's fingerprint");
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Mono, &p.fingerprint);
        if !p.tls.is_empty() {
            y = heading(c, th, m, y + gap, view_w, "The server's certificate");
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, &p.tls);
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Compare this too. Saying yes pins the key and this certificate: a store showing another certificate later is refused until you pin it again.");
        }
        y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Once added, the store's key is pinned: a store whose key changes later is refused. Its items are still reviewed before any install.");
        y + gap
    }
}

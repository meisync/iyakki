use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::jobsview::JobsView;
use iyakki_ui_sdk::runlog::RunLogPort;

const JOBS: u32 = 300; // the strip owns JOBS and the action numbers above it

pub struct JobsApp {
    jobs: JobsView,
}

impl JobsApp {
    /// The host hands the app a run-log port: the person's own detached jobs, as the core lists them.
    pub fn new(port: Box<dyn RunLogPort>) -> JobsApp {
        JobsApp { jobs: JobsView::new(port, JOBS) }
    }
}

impl UiApp for JobsApp {
    fn id(&self) -> &'static str { "jobs-demo" }
    fn title(&self) -> String { "Jobs demo".into() }
    fn wants_keyboard(&self) -> bool { self.jobs.open_log().is_some() }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match ev {
            // the clock is read here; the strip asks the core only while it is drawn
            UiEvent::Tick => self.jobs.tick(cx.now_ms),
            UiEvent::Action(a) => { self.jobs.action(*a); }
            UiEvent::Key(k) => {
                // Esc closes an open log first; the strip keeps the key when it used it
                if !self.jobs.key(*k) && *k == UiKey::Esc {
                    return Flow::Back;
                }
            }
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let m = cx.metrics();
        let g = m.gutter();
        self.jobs.draw(c, cx.colors(), &m, Rect::new(g, g, w - 2.0 * g, h - 2.0 * g));
    }
}

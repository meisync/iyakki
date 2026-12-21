//! The progress strip of the install and startup bridge as a pure model (F-INST-37; plan docs/development/INSTALL-BRIDGE-PLAN.md): the job list in,
//! the strip beside the clock out: its text ("Installing X, step 2 of 5, 40%", "3 jobs"), its percent, the number of jobs, the job a Cancel
//! tap would stop, and a failure that stays until it is dismissed. It reads nothing and draws nothing: the shell converts the core's jobs into
//! [`StripJob`]s and draws the [`Strip`]; that drawing is not written yet.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StripState {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
    Blocked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripJob {
    pub id: String,
    pub title: String,
    /// A start-up job reads "Starting", an install "Installing".
    pub start: bool,
    pub steps_done: usize,
    pub steps: usize,
    pub percent: u8,
    pub state: StripState,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Strip {
    pub visible: bool,
    pub text: String,
    /// The bar's fill; `None` when there is no running job to measure.
    pub percent: Option<u8>,
    /// Jobs that are waiting or running.
    pub count: usize,
    /// The job id a Cancel tap stops: only when exactly one job is waiting or running (with several, the tap opens the list).
    pub cancel: Option<String>,
    /// Failed or blocked jobs that are still shown (not dismissed).
    pub failed: usize,
}

/// The most characters the strip's text takes in the bar.
pub const MAX_TEXT: usize = 80;

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}\u{2026}", s.chars().take(max.saturating_sub(1)).collect::<String>())
    }
}

/// `prefix` + the title (cut to fit) + `suffix`, never longer than [`MAX_TEXT`]: the step, the percent and the failure count at the end survive.
fn compose(prefix: &str, title: &str, suffix: &str) -> String {
    let room = MAX_TEXT.saturating_sub(prefix.chars().count() + suffix.chars().count());
    format!("{prefix}{}{suffix}", cut(title, room.max(1)))
}

/// The strip for these jobs. `dismissed` are the ids of ended jobs the person already closed.
pub fn strip(jobs: &[StripJob], dismissed: &[String]) -> Strip {
    let active: Vec<&StripJob> = jobs.iter().filter(|j| matches!(j.state, StripState::Queued | StripState::Running)).collect();
    let bad: Vec<&StripJob> = jobs.iter().filter(|j| matches!(j.state, StripState::Failed(_) | StripState::Blocked(_)) && !dismissed.contains(&j.id)).collect();
    if active.is_empty() && bad.is_empty() {
        return Strip::default();
    }
    let mut out = Strip { visible: true, count: active.len(), failed: bad.len(), ..Default::default() };
    if active.len() > 1 {
        out.text = format!("{} jobs", active.len());
        let sum: usize = active.iter().map(|j| j.percent.min(100) as usize).sum();
        out.percent = Some(((sum + active.len() / 2) / active.len()) as u8);
    } else if let Some(j) = active.first() {
        out.cancel = Some(j.id.clone());
        if j.state == StripState::Running {
            let pct = j.percent.min(100);
            out.percent = Some(pct);
            let step = if j.steps == 0 { String::new() } else { format!(", step {} of {}", (j.steps_done + 1).min(j.steps), j.steps) };
            let suffix = format!("{step}, {pct}%{}", if bad.is_empty() { String::new() } else { format!(" ({} failed)", bad.len()) });
            out.text = compose(if j.start { "Starting " } else { "Installing " }, &j.title, &suffix);
        } else {
            out.text = compose("", &j.title, &format!(" is waiting{}", if bad.is_empty() { String::new() } else { format!(" ({} failed)", bad.len()) }));
        }
    } else if bad.len() == 1 {
        let j = bad[0];
        out.text = match &j.state {
            StripState::Failed(why) => cut(&format!("{} failed: {why}", j.title), MAX_TEXT),
            StripState::Blocked(why) => cut(&format!("{} {why}", j.title), MAX_TEXT),
            _ => String::new(),
        };
    } else {
        out.text = format!("{} jobs failed", bad.len());
    }
    if active.len() > 1 && !bad.is_empty() {
        out.text = format!("{} ({} failed)", out.text, bad.len());
    }
    out
}

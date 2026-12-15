//! The MANUAL TESTS port: what the "Manual tests" tab of the DOCTOR app needs, and nothing else (F-SDK-905). The checklists a PERSON goes through (sound by ear,
//! touch, Bluetooth, a camera, a hotspot ...) are the core's: the app never reads a checklist, an evidence file or a stick (the core rule). It is handed a
//! [`ManualPort`]; one [`ManualPort::load`] gives the scenarios with their steps, the answers kept so far and the state of each, already worked out; the few
//! actions (which computer this is, one answer, export, import) are their own calls and refuse in words.
//!
//! The evidence the port writes is the human level only, in the autotest runner's own file schema (`manual-tests/human/<ROW>.<clause>.<machine>.json`); that and
//! the merge of several machines' files are the port's job (`iyakki_shared::manualtest` behind the shell's port). The app only shows and asks.
//!
//! [`MemManual`] is the in-memory port for tests and the browser preview. Clones share one state. Every call is written to `calls()`, every audit line to `audit()`.

use std::cell::RefCell;
use std::rc::Rc;

/// What the person says about a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    CannotTest,
    /// Nothing is written for a skip; it is only remembered while the tab is open.
    Skip,
}

impl Verdict {
    /// The four, in the order of the buttons and the keys 1 to 4.
    pub const ALL: [Verdict; 4] = [Verdict::Pass, Verdict::Fail, Verdict::CannotTest, Verdict::Skip];

    pub fn label(self) -> &'static str {
        match self {
            Verdict::Pass => "Pass",
            Verdict::Fail => "Fail",
            Verdict::CannotTest => "Cannot test",
            Verdict::Skip => "Skip",
        }
    }
}

/// Where a scenario stands, from its steps' answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    NotStarted,
    InProgress,
    Pass,
    Fail,
    CannotTest,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::NotStarted => "not started",
            State::InProgress => "in progress",
            State::Pass => "pass",
            State::Fail => "fail",
            State::CannotTest => "cannot test",
        }
    }
}

/// One step: what to do, and what should happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub text: String,
    pub expect: String,
    /// The answer is kept as evidence. A guidance step (false) writes nothing.
    pub writes: bool,
    /// F-SDK-905: the file name of the example picture the step names (the runner's screenshot); empty: none. The picture itself comes from [`ManualPort::shot`].
    pub shot: String,
}

/// One checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub title: String,
    pub area: String,
    /// The computers it applies to, in words ("any machine", "mac mini, lenovo").
    pub machines: String,
    /// It applies to this computer.
    pub here: bool,
    /// It needs a person (the Manual column says needed).
    pub needs_person: bool,
    /// Where it comes from ("manual checklist", "autotest checklist").
    pub source: String,
    pub prereq: Vec<String>,
    pub steps: Vec<Step>,
    /// The answer of each step.
    pub verdicts: Vec<Option<Verdict>>,
    pub state: State,
    /// The last note kept with an answer of this scenario.
    pub note: String,
}

/// Everything the tab shows, read now.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Checklists {
    pub scenarios: Vec<Scenario>,
    /// Files that did not parse, named.
    pub problems: Vec<String>,
    /// The kind the person picked for this computer ("lenovo", ...); empty until picked. It is never worked out from the hardware.
    pub machine: String,
    /// The kinds that can be picked: (key, words).
    pub kinds: Vec<(String, String)>,
}

/// The longest note kept with an answer.
pub const MAX_NOTE: usize = 600;

/// What the tab says when an answer is given before the person has picked the computer.
pub const PICK_FIRST: &str = "Pick which computer this is first (Manual tests, key k): the answers are filed under that name and the program never guesses it.";

/// What the Manual tests tab asks of the rest of the system.
pub trait ManualPort {
    /// Read the checklists and the answers kept in the person's home folder (and the skips made since the tab opened).
    fn load(&mut self) -> Checklists;
    /// Keep which computer this is (one of `Checklists::kinds`); the sentence that says so, or why not.
    fn pick_machine(&mut self, kind: &str) -> Result<String, String>;
    /// Record the person's answer for one step with the note; a skip writes nothing. The sentence that says what was kept, or why not.
    fn record(&mut self, scenario: usize, step: usize, verdict: Verdict, note: &str) -> Result<String, String>;
    /// Write every answer as one file for the team; the sentence that says where.
    fn export(&mut self) -> Result<String, String>;
    /// Merge the files other machines sent (the import folder and the sticks DISKS opened); the sentence that says what happened, or why not.
    fn import(&mut self) -> Result<String, String>;
    /// F-SDK-905: the example picture step `step` of scenario `scenario` names (`Step::shot`), as pixels no larger than the SDK's image limit; `None` when the
    /// file is not on this computer or cannot be read (the tab then says so in words). Asked once for each step the person looks at.
    fn shot(&mut self, _scenario: usize, _step: usize) -> Option<crate::canvas::Image> {
        None
    }
}

/// The state of a scenario from its steps' answers (the rule the real port uses: a failure wins, then anything open or skipped keeps it in progress).
pub fn state_of(steps: &[Step], verdicts: &[Option<Verdict>]) -> State {
    // a guidance step leaves no file, so only the steps that write count (all of them when none does)
    let idx: Vec<usize> = (0..steps.len()).filter(|&i| steps[i].writes).collect();
    let v: Vec<Option<Verdict>> = if idx.is_empty() { verdicts.to_vec() } else { idx.into_iter().map(|i| verdicts.get(i).copied().flatten()).collect() };
    let answered = v.iter().filter(|x| x.is_some()).count();
    if answered == 0 {
        State::NotStarted
    } else if v.contains(&Some(Verdict::Fail)) {
        State::Fail
    } else if answered < v.len() || v.contains(&Some(Verdict::Skip)) {
        State::InProgress
    } else if v.contains(&Some(Verdict::CannotTest)) {
        State::CannotTest
    } else {
        State::Pass
    }
}

struct Mem {
    sets: Vec<Scenario>,
    problems: Vec<String>,
    machine: String,
    kinds: Vec<(String, String)>,
    calls: Vec<String>,
    audit: Vec<(String, String)>,
    /// What was written as evidence: (scenario id, step, verdict, note).
    evidence: Vec<(String, usize, Verdict, String)>,
    refuse: Option<String>,
    imports: Vec<(String, usize, Verdict)>,
    exported: u32,
    /// F-SDK-905: the example pictures by (scenario, step).
    shots: Vec<((usize, usize), crate::canvas::Image)>,
}

/// The in-memory port.
#[derive(Clone)]
pub struct MemManual(Rc<RefCell<Mem>>);

impl MemManual {
    pub fn new(scenarios: Vec<Scenario>) -> MemManual {
        let kinds = [("mac-mini-2018", "Mac mini (2018)"), ("macbook-pro", "MacBook Pro"), ("lenovo", "Lenovo"), ("hp", "HP"), ("raspberry-pi", "Raspberry Pi"), ("kv260", "KV260"), ("jetson", "Jetson"), ("other", "Other computer")].iter().map(|(k, w)| (k.to_string(), w.to_string())).collect();
        MemManual(Rc::new(RefCell::new(Mem { sets: scenarios, problems: Vec::new(), machine: String::new(), kinds, calls: Vec::new(), audit: Vec::new(), evidence: Vec::new(), refuse: None, imports: Vec::new(), exported: 0, shots: Vec::new() })))
    }

    /// A scenario of `n` steps (the first two write evidence, the rest of a longer one too) for tests and the preview.
    /// The example picture of a step (F-SDK-905).
    pub fn set_shot(&self, scenario: usize, step: usize, img: crate::canvas::Image) {
        self.0.borrow_mut().shots.push(((scenario, step), img));
    }

    pub fn scenario(id: &str, title: &str, area: &str, steps: usize) -> Scenario {
        let st: Vec<Step> = (0..steps).map(|i| Step { text: format!("Do thing {} of {title}.", i + 1), expect: format!("You see result {}.", i + 1), writes: true, shot: String::new() }).collect();
        Scenario { id: id.into(), title: title.into(), area: area.into(), machines: "any machine".into(), here: true, needs_person: true, source: "manual checklist".into(), prereq: vec!["Headphones are plugged in.".into()], verdicts: vec![None; st.len()], steps: st, state: State::NotStarted, note: String::new() }
    }

    /// Four checklists in three areas, the second made for a Lenovo only: the data of the browser preview and of the pictures.
    pub fn demo() -> MemManual {
        let mut b = MemManual::scenario("BT-PAIR-01", "Pair a Bluetooth speaker", "Bluetooth", 3);
        b.machines = "lenovo".into();
        b.here = false;
        let mut c = MemManual::scenario("CAM-01", "Camera picture", "Camera", 2);
        c.needs_person = false;
        let m = MemManual::new(vec![MemManual::scenario("SND-EAR-01", "Sound by ear", "Sound", 4), b, c, MemManual::scenario("SND-EAR-02", "Volume keys", "Sound", 2)]);
        m.0.borrow_mut().problems = vec![];
        m
    }

    /// The computer is already picked (a test that is not about the pick).
    pub fn set_machine(&self, kind: &str) {
        self.0.borrow_mut().machine = kind.to_string();
    }

    /// The next write is refused with this sentence.
    pub fn refuse(&self, why: Option<&str>) {
        self.0.borrow_mut().refuse = why.map(str::to_string);
    }

    /// Files from another machine that the next import will merge: (scenario id, step, verdict).
    pub fn set_import(&self, files: Vec<(&str, usize, Verdict)>) {
        self.0.borrow_mut().imports = files.into_iter().map(|(s, i, v)| (s.to_string(), i, v)).collect();
    }

    pub fn set_problems(&self, p: Vec<String>) {
        self.0.borrow_mut().problems = p;
    }

    pub fn machine(&self) -> String {
        self.0.borrow().machine.clone()
    }
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    /// What was written as evidence: (scenario id, step, verdict, note).
    pub fn evidence(&self) -> Vec<(String, usize, Verdict, String)> {
        self.0.borrow().evidence.clone()
    }
    pub fn exports(&self) -> u32 {
        self.0.borrow().exported
    }
}

impl ManualPort for MemManual {
    fn load(&mut self) -> Checklists {
        let mut m = self.0.borrow_mut();
        m.calls.push("load".into());
        let scenarios = m
            .sets
            .iter()
            .map(|s| {
                let mut s = s.clone();
                s.state = state_of(&s.steps, &s.verdicts);
                s
            })
            .collect();
        Checklists { scenarios, problems: m.problems.clone(), machine: m.machine.clone(), kinds: m.kinds.clone() }
    }

    fn pick_machine(&mut self, kind: &str) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("pick {kind}"));
        if let Some(e) = m.refuse.clone() {
            return Err(format!("The choice could not be saved: {e}"));
        }
        let Some(words) = m.kinds.iter().find(|(k, _)| k == kind).map(|(_, w)| w.clone()) else { return Err(format!("`{kind}` is not one of the computers on the list.")) };
        m.machine = kind.to_string();
        m.audit.push(("manual.machine".into(), kind.into()));
        Ok(format!("This computer is a {words}. The answers are filed under {kind}."))
    }

    fn record(&mut self, scenario: usize, step: usize, verdict: Verdict, note: &str) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("record {scenario} {step} {}", verdict.label()));
        if m.machine.is_empty() {
            return Err(PICK_FIRST.into());
        }
        if scenario >= m.sets.len() || step >= m.sets[scenario].steps.len() {
            return Err("There is no such step.".into());
        }
        if verdict == Verdict::Skip {
            if m.sets[scenario].verdicts[step].is_none() {
                m.sets[scenario].verdicts[step] = Some(Verdict::Skip);
            }
            return Ok("Skipped; nothing is written.".into());
        }
        if let Some(e) = m.refuse.clone() {
            return Err(format!("The answer could not be saved: {e}"));
        }
        let id = m.sets[scenario].id.clone();
        if m.sets[scenario].steps[step].writes {
            m.evidence.push((id.clone(), step, verdict, note.to_string()));
        }
        m.sets[scenario].verdicts[step] = Some(verdict);
        m.sets[scenario].note = note.to_string();
        m.audit.push(("manual.record".into(), format!("{id} step {} {}", step + 1, verdict.label().to_lowercase())));
        Ok(format!("Step {} {}.", step + 1, verdict.label().to_lowercase()))
    }

    fn shot(&mut self, scenario: usize, step: usize) -> Option<crate::canvas::Image> {
        let mut m = self.0.borrow_mut();
        m.calls.push(format!("shot {scenario} {step}"));
        m.shots.iter().find(|(k, _)| *k == (scenario, step)).map(|(_, i)| i.clone())
    }

    fn export(&mut self) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push("export".into());
        if let Some(e) = m.refuse.clone() {
            return Err(format!("Export failed: {e}"));
        }
        m.exported += 1;
        let path = format!("manual-tests/export/answers-{}.json", m.exported);
        m.audit.push(("manual.export".into(), path.clone()));
        Ok(format!("Exported to {path} in your home folder. Send that one file to the team."))
    }

    fn import(&mut self) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.calls.push("import".into());
        let files = std::mem::take(&mut m.imports);
        if files.is_empty() {
            return Err("No file to merge. Put the other machines' files in the folder manual-tests/import in your home folder, or on a stick DISKS opened.".into());
        }
        let mut added = 0;
        for (id, i, v) in &files {
            if let Some(s) = m.sets.iter_mut().find(|s| &s.id == id) {
                if *i < s.verdicts.len() && s.verdicts[*i].is_none() {
                    s.verdicts[*i] = Some(*v);
                    added += 1;
                }
            }
        }
        m.audit.push(("manual.import".into(), format!("{} files, {added} new", files.len())));
        Ok(format!("Merged {} file{}: {added} new, 0 newer, {} already here.", files.len(), if files.len() == 1 { "" } else { "s" }, files.len() - added))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_follows_the_answers_and_a_guidance_step_does_not_count() {
        let mut s = MemManual::scenario("X", "x", "a", 3);
        s.steps[2].writes = false;
        assert_eq!(state_of(&s.steps, &[None, None, None]), State::NotStarted);
        assert_eq!(state_of(&s.steps, &[Some(Verdict::Pass), None, None]), State::InProgress);
        assert_eq!(state_of(&s.steps, &[Some(Verdict::Pass), Some(Verdict::Pass), None]), State::Pass);
        assert_eq!(state_of(&s.steps, &[Some(Verdict::Pass), Some(Verdict::Skip), None]), State::InProgress);
        assert_eq!(state_of(&s.steps, &[Some(Verdict::Pass), Some(Verdict::CannotTest), None]), State::CannotTest);
        assert_eq!(state_of(&s.steps, &[Some(Verdict::Fail), None, None]), State::Fail);
    }

    #[test]
    fn answers_need_the_computer_first_a_skip_writes_nothing_and_the_memory_port_keeps_the_rest() {
        let mut m = MemManual::demo();
        assert_eq!(m.record(0, 0, Verdict::Pass, "").unwrap_err(), PICK_FIRST);
        assert!(m.pick_machine("toaster").is_err());
        assert!(m.pick_machine("lenovo").unwrap().contains("Lenovo"));
        m.record(0, 0, Verdict::Skip, "").unwrap();
        assert!(m.evidence().is_empty());
        m.record(0, 0, Verdict::Pass, "loud and clear").unwrap();
        assert_eq!(m.evidence().len(), 1);
        assert_eq!(m.load().scenarios[0].state, State::InProgress);
        m.refuse(Some("disk is full"));
        assert!(m.record(0, 1, Verdict::Pass, "").unwrap_err().contains("disk is full"));
        assert!(m.import().is_err());
    }
}

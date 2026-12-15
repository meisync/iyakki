//! The store of check-up results (F-SDK-7504): the last DOCTOR run of each computer and the last widget evidence run, kept in one small JSON file so the
//! Settings Check-ups page can say what is proven on which machine.
//!
//! What: [`Store`] over `<folder>/checkups.json` (the folder is the person's `.iyakki` folder under their home; the DOCTOR app writes a DOCTOR run when
//! its slow reads end, the evidence runner (`dist/autotest/evidencerun.py`, over `iyakki dev files push`) writes the evidence record). Why: until now the
//! page answered "no run" because nothing kept the runs. How to remove: delete this module, the DOCTOR hook (`record_doctor` call in `doctor_sdk.rs`) and
//! the real port `RealCheckups`; the page then says there is no run again.
//!
//! The file holds no secret: a computer name (the machine's own name), a time, a state word and one plain sentence. The text is cut and has its control
//! characters taken out on the way in, and a record that names more than [`MAX_COMPUTERS`] computers drops the oldest.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The file's name in the folder.
pub const FILE: &str = "checkups.json";

/// A second file the evidence runner pushes from another computer (`iyakki dev files push`): same shape; [`Store::read`] takes from it what is newer than
/// the main file. The core never writes it, so a runner never races the DOCTOR hook over one file.
pub const IMPORT_FILE: &str = "checkups-import.json";

/// The folder the results are kept in, under the person's home folder.
pub fn folder(home: &Path) -> PathBuf {
    home.join(".iyakki")
}

/// How many computers one file remembers (the oldest run goes first).
pub const MAX_COMPUTERS: usize = 32;

/// The longest sentence kept for a result.
const MAX_TEXT: usize = 300;

/// How a check ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Pass,
    CouldNotRun,
    Fail,
}

/// One DOCTOR run of one computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doctor {
    /// Unix seconds.
    pub unix: i64,
    pub state: State,
    /// What was found or why it could not run; empty for a pass.
    #[serde(default)]
    pub detail: String,
}

/// The widget evidence run (how many checks it looked at and how it ended).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub unix: i64,
    pub checked: u32,
    pub state: State,
    #[serde(default)]
    pub detail: String,
}

/// Everything the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Records {
    /// By the computer's name.
    #[serde(default)]
    pub doctor: BTreeMap<String, Doctor>,
    #[serde(default)]
    pub evidence: Option<Evidence>,
}

/// A text for the file: one line, no control character, cut.
fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(MAX_TEXT).collect::<String>().trim().to_string()
}

pub struct Store {
    path: PathBuf,
    import: PathBuf,
}

fn load(path: &Path) -> Records {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

impl Store {
    /// The store in `folder` (made when something is written).
    pub fn new(folder: &Path) -> Store {
        Store { path: folder.join(FILE), import: folder.join(IMPORT_FILE) }
    }

    /// What the file holds; nothing when it is missing, and nothing (never a panic) when it cannot be read as the file's own shape.
    pub fn read(&self) -> Records {
        let mut r = self.own();
        let imp = load(&self.import);
        for (name, d) in imp.doctor {
            if r.doctor.get(&name).is_none_or(|have| have.unix < d.unix) {
                r.doctor.insert(name, d);
            }
        }
        if let Some(e) = imp.evidence {
            if r.evidence.as_ref().is_none_or(|have| have.unix < e.unix) {
                r.evidence = Some(e);
            }
        }
        r
    }

    /// What the main file holds, without the pushed one (what a write starts from).
    fn own(&self) -> Records {
        load(&self.path)
    }

    fn write(&self, r: &Records) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("the check-up results could not be kept: {e}"))?;
        }
        let text = serde_json::to_string_pretty(r).map_err(|e| e.to_string())?;
        // written beside the file and renamed, so a reader never sees half a file
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("the check-up results could not be kept: {e}"))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| format!("the check-up results could not be kept: {e}"))
    }

    /// Keeps the last DOCTOR run of `computer` (replacing its older one).
    pub fn record_doctor(&self, computer: &str, unix: i64, state: State, detail: &str) -> Result<(), String> {
        let name = clean(computer);
        if name.is_empty() {
            return Err("a check-up needs the name of the computer".into());
        }
        let mut r = self.own();
        r.doctor.insert(name, Doctor { unix, state, detail: clean(detail) });
        while r.doctor.len() > MAX_COMPUTERS {
            let Some(oldest) = r.doctor.iter().min_by_key(|(_, d)| d.unix).map(|(k, _)| k.clone()) else { break };
            r.doctor.remove(&oldest);
        }
        self.write(&r)
    }

    /// Keeps the last evidence run.
    pub fn record_evidence(&self, unix: i64, checked: u32, state: State, detail: &str) -> Result<(), String> {
        let mut r = self.own();
        r.evidence = Some(Evidence { unix, checked, state, detail: clean(detail) });
        self.write(&r)
    }
}

/// The state and sentence of a DOCTOR run from what it found: `problems` are the sentences of the findings that are problems (not warnings or notes).
pub fn doctor_outcome(problems: &[String]) -> (State, String) {
    match problems.split_first() {
        None => (State::Pass, String::new()),
        Some((first, rest)) if rest.is_empty() => (State::Fail, first.clone()),
        Some((first, rest)) => (State::Fail, format!("{first} (and {} more)", rest.len())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let base = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
        let mut r = [0u8; 4];
        iyakki_sec::random_fill(&mut r).unwrap();
        let d = Path::new(&base).join(format!("checkups-{tag}-{:02x}{:02x}{:02x}{:02x}", r[0], r[1], r[2], r[3]));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_missing_or_broken_file_reads_as_no_run() {
        let d = dir("missing");
        let s = Store::new(&d);
        assert_eq!(s.read(), Records::default());
        std::fs::write(d.join(FILE), "{ this is not json").unwrap();
        assert_eq!(s.read(), Records::default(), "a broken file is no run, never a panic");
    }

    #[test]
    fn the_last_run_of_a_computer_replaces_its_older_one_and_others_stay() {
        let d = dir("replace");
        let s = Store::new(&d);
        s.record_doctor("Kitchen", 100, State::Fail, "the disk is full").unwrap();
        s.record_doctor("Office", 150, State::CouldNotRun, "the cluster is not reachable").unwrap();
        s.record_doctor("Kitchen", 200, State::Pass, "").unwrap();
        let r = s.read();
        assert_eq!(r.doctor.len(), 2);
        assert_eq!(r.doctor["Kitchen"], Doctor { unix: 200, state: State::Pass, detail: String::new() });
        assert_eq!(r.doctor["Office"].state, State::CouldNotRun);
    }

    #[test]
    fn the_evidence_run_is_kept_beside_the_doctor_runs() {
        let d = dir("evidence");
        let s = Store::new(&d);
        s.record_doctor("A", 1, State::Pass, "").unwrap();
        s.record_evidence(500, 24, State::Fail, "pane:text is blank").unwrap();
        let r = s.read();
        assert_eq!(r.evidence, Some(Evidence { unix: 500, checked: 24, state: State::Fail, detail: "pane:text is blank".into() }));
        assert_eq!(r.doctor.len(), 1, "writing the evidence kept the DOCTOR run");
    }

    #[test]
    fn text_is_cut_to_one_line_and_a_nameless_computer_is_refused() {
        let d = dir("clean");
        let s = Store::new(&d);
        s.record_doctor("Box\n", 1, State::Fail, &format!("line one\nline two {}", "x".repeat(1000))).unwrap();
        let r = s.read();
        let got = &r.doctor["Box"];
        assert!(!got.detail.contains('\n') && got.detail.chars().count() <= 300);
        assert!(s.record_doctor("  ", 1, State::Pass, "").is_err());
    }

    #[test]
    fn only_so_many_computers_are_kept_and_the_oldest_goes() {
        let d = dir("many");
        let s = Store::new(&d);
        for i in 0..(MAX_COMPUTERS as i64 + 3) {
            s.record_doctor(&format!("c{i}"), 1000 + i, State::Pass, "").unwrap();
        }
        let r = s.read();
        assert_eq!(r.doctor.len(), MAX_COMPUTERS);
        assert!(!r.doctor.contains_key("c0") && r.doctor.contains_key(&format!("c{}", MAX_COMPUTERS + 2)));
    }

    #[test]
    fn the_outcome_of_a_run_names_the_first_problem_and_counts_the_rest() {
        assert_eq!(doctor_outcome(&[]), (State::Pass, String::new()));
        assert_eq!(doctor_outcome(&["Disk full".into()]), (State::Fail, "Disk full".into()));
        assert_eq!(doctor_outcome(&["Disk full".into(), "No sound".into(), "No clock".into()]), (State::Fail, "Disk full (and 2 more)".into()));
    }

    #[test]
    fn a_pushed_file_adds_what_is_newer_and_never_replaces_a_newer_run() {
        let d = dir("import");
        let s = Store::new(&d);
        s.record_doctor("Kitchen", 300, State::Pass, "").unwrap();
        let pushed = Records {
            doctor: BTreeMap::from([
                ("Kitchen".to_string(), Doctor { unix: 100, state: State::Fail, detail: "old".into() }),
                ("Garage".to_string(), Doctor { unix: 50, state: State::Fail, detail: "the disk is full".into() }),
            ]),
            evidence: Some(Evidence { unix: 400, checked: 10, state: State::Pass, detail: String::new() }),
        };
        std::fs::write(d.join(IMPORT_FILE), serde_json::to_string(&pushed).unwrap()).unwrap();
        let r = s.read();
        assert_eq!(r.doctor["Kitchen"].state, State::Pass, "the newer own run stays");
        assert_eq!(r.doctor["Garage"].detail, "the disk is full");
        assert_eq!(r.evidence.map(|e| e.checked), Some(10));
        // a write does not copy the pushed records into the main file
        s.record_doctor("Office", 500, State::Pass, "").unwrap();
        let own: Records = serde_json::from_str(&std::fs::read_to_string(d.join(FILE)).unwrap()).unwrap();
        assert!(!own.doctor.contains_key("Garage"));
    }

    #[test]
    fn the_file_is_the_documented_shape() {
        let d = dir("shape");
        let s = Store::new(&d);
        s.record_evidence(7, 3, State::CouldNotRun, "no device").unwrap();
        let text = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(text.contains("\"could-not-run\"") && text.contains("\"checked\": 3"), "{text}");
        assert!(!d.join("checkups.json.tmp").exists(), "the temporary file is gone");
    }
}

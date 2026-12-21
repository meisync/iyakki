use super::*;
use serde_json::json;
use std::collections::VecDeque;

pub(crate) fn not_reached() -> Value {
    json!({"devices":{"nvidia_gpu":[{"available":true,"driver_version":"595.99.02","name":"NVIDIA GeForce RTX 4070 Laptop GPU","uuid":"GPU-x"}]}})
}
pub(crate) fn reached() -> Value {
    json!({"devices":{"nvidia_gpu":[{"available":true,"index":0,"name":"NVIDIA GeForce RTX 4070 Laptop GPU","vram_gb":7.99609375}]}})
}
pub(crate) fn model(name: &str, kind: &str, last_use: u64, busy: bool) -> Value {
    json!({"model_name":name,"type":kind,"device":"gpu","is_busy":busy,"is_streaming":false,"last_use":last_use,"launch_command":["/opt/lemonade/.cache/lemonade/bin/llamacpp/cuda/llama-server"]})
}
pub(crate) fn health(models: Vec<Value>) -> Value {
    json!({"status":"ok","all_models_loaded":models})
}

/// A machine in a test: the answers are queues (the last one repeats), every call is counted. The edge it stands for: Lemonade (a model
/// engine in a pod, with an NVIDIA card the test computer does not have) and the cluster's kubectl. Everything on this side is the real code;
/// the chat tools' test (`lemonadememorytools`) uses this same one.
#[derive(Default)]
pub(crate) struct Fake {
    /// system-info before the restart.
    pub(crate) info: Option<Value>,
    /// system-info answers after the restart, in order (the last repeats).
    pub(crate) info_after: VecDeque<Option<Value>>,
    pub(crate) healths: VecDeque<Option<Value>>,
    pub(crate) sizes: BTreeMap<String, u64>,
    pub(crate) unloads: Vec<Option<String>>,
    pub(crate) unload_err: Option<String>,
    /// How many `card_ready` looks say no first.
    pub(crate) not_ready_for: u32,
    pub(crate) restart_err: Option<String>,
    pub(crate) restarts: u32,
    pub(crate) info_calls: u32,
    pub(crate) slept: u64,
    pub(crate) notes: Vec<String>,
}

fn next<T: Clone>(q: &mut VecDeque<T>) -> Option<T> {
    if q.len() > 1 { q.pop_front() } else { q.front().cloned() }
}

impl Ops for Fake {
    fn health(&mut self) -> Option<Value> {
        next(&mut self.healths).flatten()
    }
    fn system_info(&mut self) -> Option<Value> {
        self.info_calls += 1;
        if self.restarts == 0 { self.info.clone() } else { next(&mut self.info_after).flatten() }
    }
    fn sizes(&mut self) -> BTreeMap<String, u64> {
        self.sizes.clone()
    }
    fn unload(&mut self, model: Option<&str>) -> Result<(), String> {
        self.unloads.push(model.map(str::to_string));
        match &self.unload_err {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
    fn card_ready(&mut self) -> bool {
        if self.not_ready_for > 0 {
            self.not_ready_for -= 1;
            return false;
        }
        true
    }
    fn restart(&mut self) -> Result<(), String> {
        self.restarts += 1;
        match &self.restart_err {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
    fn sleep(&mut self, d: Duration) {
        self.slept += d.as_secs();
    }
    fn note(&mut self, line: &str) {
        self.notes.push(line.to_string());
    }
}

#[test]
fn a_lemonade_that_reaches_the_card_is_not_restarted() {
    let mut f = Fake { info: Some(reached()), ..Default::default() };
    assert_eq!(check_after_start(&mut f, Compute::Gpu, true, 6).unwrap(), "Lemonade reaches NVIDIA GeForce RTX 4070 Laptop GPU (8.0 GB)");
    assert_eq!((f.restarts, f.slept), (0, 0));
}

#[test]
fn the_container_that_started_before_the_device_plugin_is_restarted_once_and_then_reaches_the_card() {
    // 2026-12-20, Legion Pro 5: the card by name only. The specs come a little later; the old pod answers twice more after the restart.
    let mut f = Fake { info: Some(not_reached()), not_ready_for: 2, info_after: VecDeque::from([Some(not_reached()), None, Some(reached())]), healths: VecDeque::from([Some(health(vec![]))]), ..Default::default() };
    let said = check_after_start(&mut f, Compute::Gpu, true, 12).unwrap();
    assert!(said.starts_with("Lemonade reaches NVIDIA GeForce RTX 4070 Laptop GPU (8.0 GB) after one restart"), "{said}");
    assert_eq!(f.restarts, 1);
    assert_eq!(f.slept, 2 * 5 + 3 * 5, "two waits for the specs, three looks after the restart");
    assert!(f.notes.len() == 1 && f.notes[0].contains("restarting Lemonade once") && f.notes[0].contains("device plugin"), "{:?}", f.notes);
}

#[test]
fn the_cpu_choice_and_a_computer_without_the_driver_are_left_alone_without_one_call() {
    for (compute, installed, word) in [(Compute::Cpu, true, "CPU"), (Compute::Gpu, false, "not installed")] {
        let mut f = Fake { info: Some(not_reached()), ..Default::default() };
        let said = check_after_start(&mut f, compute, installed, 6).unwrap();
        assert!(said.contains("left as it is") && said.contains(word), "{said}");
        assert_eq!((f.restarts, f.info_calls, f.slept), (0, 0, 0));
    }
}

#[test]
fn a_lemonade_that_does_not_answer_is_not_restarted() {
    let mut f = Fake::default();
    let said = check_after_start(&mut f, Compute::Gpu, true, 4).unwrap();
    assert!(said.contains("does not answer"), "{said}");
    assert_eq!((f.restarts, f.info_calls, f.slept), (0, 4, 15));
}

#[test]
fn it_is_restarted_only_once_and_a_card_that_is_still_not_reached_is_an_error_that_names_repair() {
    let mut f = Fake { info: Some(not_reached()), info_after: VecDeque::from([Some(not_reached())]), ..Default::default() };
    let e = check_after_start(&mut f, Compute::Gpu, true, 5).unwrap_err();
    assert!(e.contains("restarted once and still does not reach the card") && e.contains("press Repair") && e.contains("RAM"), "{e}");
    assert_eq!(f.restarts, 1, "never a second restart");
}

#[test]
fn without_the_cards_specs_nothing_is_restarted() {
    let mut f = Fake { info: Some(not_reached()), not_ready_for: 100, ..Default::default() };
    let e = check_after_start(&mut f, Compute::Gpu, true, 3).unwrap_err();
    assert!(e.contains("not ready") && e.contains("was not restarted") && e.contains("Repair"), "{e}");
    assert_eq!((f.restarts, f.slept), (0, 10));
}

#[test]
fn an_answer_that_is_being_given_is_not_cut_by_the_restart() {
    let busy = Some(health(vec![model("Qwen", "llm", 1, true)]));
    let idle = Some(health(vec![model("Qwen", "llm", 2, false)]));
    let mut f = Fake { info: Some(not_reached()), info_after: VecDeque::from([Some(reached())]), healths: VecDeque::from([busy.clone(), busy, idle]), ..Default::default() };
    check_after_start(&mut f, Compute::Gpu, true, 12).unwrap();
    assert_eq!(f.restarts, 1);
    assert_eq!(f.slept, 2 * 5 + 5, "two waits while the model answered, one look after the restart");
}

#[test]
fn a_restart_that_fails_says_why() {
    let mut f = Fake { info: Some(not_reached()), restart_err: Some("deployments.apps \"lemonade\" not found".into()), ..Default::default() };
    let e = check_after_start(&mut f, Compute::Gpu, true, 3).unwrap_err();
    assert!(e.contains("Restarting Lemonade failed") && e.contains("not found"), "{e}");
}

#[test]
fn the_idle_watch_unloads_each_unused_model_by_name_and_reports_a_refusal() {
    let h = Some(health(vec![model("Qwen", "llm", 10, false), model("Whisper-Tiny", "transcription", 11, false)]));
    let mut f = Fake { healths: VecDeque::from([h]), ..Default::default() };
    let mut w = IdleWatch::default();
    assert!(watch_once(&mut f, &mut w, 0, KeepLoaded::Min2).is_empty());
    assert!(watch_once(&mut f, &mut w, 119, KeepLoaded::Min2).is_empty());
    let r = watch_once(&mut f, &mut w, 120, KeepLoaded::Min2);
    assert_eq!(f.unloads, [Some("Qwen".to_string()), Some("Whisper-Tiny".to_string())], "each by its name, never all at once");
    assert_eq!(r[0].as_ref().unwrap(), "Lemonade: Qwen was unloaded after 2 min without use (it loads again on the next use)");
    // "always" never unloads; a refusal is an error line; no answer is no line
    let mut f2 = Fake { healths: f.healths.clone(), unload_err: Some("HTTP 500".into()), ..Default::default() };
    let mut w = IdleWatch::default();
    watch_once(&mut f2, &mut w, 0, KeepLoaded::Always);
    assert!(watch_once(&mut f2, &mut w, 99_999, KeepLoaded::Always).is_empty() && f2.unloads.is_empty());
    let r = watch_once(&mut f2, &mut w, 100_000, KeepLoaded::Min15);
    assert!(r.len() == 2 && r[0].as_ref().unwrap_err().contains("could not be unloaded: HTTP 500"), "{r:?}");
    assert!(watch_once(&mut Fake::default(), &mut w, 200_000, KeepLoaded::Min2).is_empty());
}

#[test]
fn unload_now_frees_everything_refuses_while_a_model_answers_and_checks_that_it_worked() {
    let two = Some(health(vec![model("Qwen", "llm", 10, false), model("kokoro-v1", "tts", 11, false)]));
    let mut f = Fake { healths: VecDeque::from([two.clone(), Some(health(vec![]))]), ..Default::default() };
    let said = unload_now(&mut f).unwrap();
    assert!(said.starts_with("Unloaded Qwen, kokoro-v1: Lemonade holds no model in memory now."), "{said}");
    assert_eq!(f.unloads, [None], "one call for all");
    let mut f = Fake { healths: VecDeque::from([Some(health(vec![]))]), ..Default::default() };
    assert!(unload_now(&mut f).unwrap().contains("nothing to unload") && f.unloads.is_empty());
    let mut f = Fake { healths: VecDeque::from([Some(health(vec![model("Qwen", "llm", 10, true)]))]), ..Default::default() };
    assert!(unload_now(&mut f).unwrap_err().contains("Qwen is answering right now") && f.unloads.is_empty());
    let mut f = Fake { healths: VecDeque::from([two]), ..Default::default() };
    assert!(unload_now(&mut f).unwrap_err().contains("still loaded"), "an unload that changed nothing is not reported as done");
    assert!(unload_now(&mut Fake::default()).unwrap_err().contains("does not answer"));
}

#[test]
fn the_status_says_on_gpu_with_the_card_or_in_ram_and_the_setting() {
    let h = Some(health(vec![model("Qwen", "llm", 10, false)]));
    let sizes: BTreeMap<String, u64> = [("Qwen".to_string(), 3379u64)].into_iter().collect();
    let mut f = Fake { healths: VecDeque::from([h.clone()]), info: Some(reached()), sizes: sizes.clone(), ..Default::default() };
    let s = status(&mut f, KeepLoaded::Min5).unwrap();
    assert!(s.contains("Qwen (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB.") && s.contains("Keep the model loaded: 5 min."), "{s}");
    let mut f = Fake { healths: VecDeque::from([h]), info: Some(not_reached()), sizes, ..Default::default() };
    let s = status(&mut f, KeepLoaded::Always).unwrap();
    assert!(s.contains("Qwen (llm) is in RAM: about 3.3 GB") && s.contains("did not reach the NVIDIA card"), "{s}");
    assert!(status(&mut Fake::default(), KeepLoaded::Min5).unwrap_err().contains("does not answer"));
}

#[test]
fn the_sizes_come_from_the_model_list_in_mib() {
    let s = sizes_of(&json!({"data":[{"id":"Qwen","size":3.3},{"id":"none"},{"id":"zero","size":0.0}]}));
    assert_eq!(s.into_iter().collect::<Vec<_>>(), [("Qwen".to_string(), 3379u64)]);
    assert!(sizes_of(&json!({})).is_empty());
}

#[test]
fn the_card_is_ready_when_its_cdi_spec_is_written() {
    let root = iyakki_testkit::TestRoot::new("lemonade-cdi");
    assert!(!crate::gpu_steps::nvidia_spec_written(root.path()));
    std::fs::write(root.dir("var/run/cdi").join("nvidia.com-gpu.json"), "{}").unwrap();
    assert!(crate::gpu_steps::nvidia_spec_written(root.path()));
}

#[test]
fn the_watch_only_touches_a_lemonade_this_iyakki_installed() {
    let root = iyakki_testkit::TestRoot::new("lemonade-ours");
    assert!(!ours(root.path()), "no marker of the Store's Lemonade item: a server the person runs by hand is never unloaded or restarted");
}

#[test]
fn the_settings_page_gets_one_line_per_loaded_model_and_none_when_nothing_is_loaded_or_nothing_answers() {
    let h = Some(health(vec![model("Qwen", "llm", 10, false), model("Other", "embedding", 11, false)]));
    let sizes: BTreeMap<String, u64> = [("Qwen".to_string(), 3379u64)].into_iter().collect();
    let mut f = Fake { healths: VecDeque::from([h]), info: Some(reached()), sizes, ..Default::default() };
    assert_eq!(memory_lines(&mut f), ["Qwen (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB.", "Other (embedding) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU (8.0 GB)."]);
    let mut f = Fake { healths: VecDeque::from([Some(health(vec![]))]), info: Some(reached()), ..Default::default() };
    assert!(memory_lines(&mut f).is_empty());
    assert_eq!(f.info_calls, 0, "nothing loaded: the card is not asked");
    assert!(memory_lines(&mut Fake::default()).is_empty());
}

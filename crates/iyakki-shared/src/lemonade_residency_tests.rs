use super::*;
use serde_json::json;

/// The health answer of Lemonade 2026.42.1 on the Legion Pro 5 (2026-12-20), shortened: three models, the chat model claimed as `gpu`.
fn health() -> Value {
    json!({"status":"ok","all_models_loaded":[
        {"model_name":"Whisper-Tiny","type":"transcription","device":"gpu","is_busy":false,"is_streaming":false,"last_use":3698216u64,
         "launch_command":["/opt/lemonade/.cache/lemonade/bin/whispercpp/vulkan/whisper-server","-m","x.bin","--port","8001"]},
        {"model_name":"kokoro-v1","type":"tts","device":"cpu","is_busy":false,"is_streaming":false,"last_use":3697747u64,
         "launch_command":["/opt/lemonade/.cache/lemonade/bin/kokoro/cpu/koko","-m","k.onnx"]},
        {"model_name":"Qwen3-VL-4B-Instruct-GGUF","type":"llm","device":"gpu","is_busy":false,"is_streaming":false,"last_use":3574580u64,
         "launch_command":["/opt/lemonade/.cache/lemonade/bin/llamacpp/cuda/llama-server","-m","q.gguf","--ctx-size","16384"]}],
        "max_models":{"llm":1,"transcription":1,"tts":1}})
}

/// system-info of the container that started before the NVIDIA device plugin: the card by name only.
fn info_not_reached() -> Value {
    json!({"devices":{"amd_gpu":[{"available":true,"name":"AMD Radeon 610M (gfx1036)","vram_gb":0.5}],
        "nvidia_gpu":[{"available":true,"driver_version":"595.99.02","family":"sm_89","name":"NVIDIA GeForce RTX 4070 Laptop GPU","uuid":"GPU-x"}]}})
}

/// The same after Lemonade was restarted: it read the card's memory.
fn info_reached() -> Value {
    json!({"devices":{"nvidia_gpu":[{"available":true,"compute_capability":"8.9","driver_version":"595.99.02","index":0,"name":"NVIDIA GeForce RTX 4070 Laptop GPU","vram_gb":7.99609375}]}})
}

fn qwen(loaded: &[Loaded]) -> Loaded {
    loaded.iter().find(|m| m.kind == "llm").cloned().expect("the chat model is in the health answer")
}

#[test]
fn keep_loaded_has_four_choices_five_minutes_by_default_and_refuses_other_numbers() {
    assert_eq!(KeepLoaded::default(), KeepLoaded::Min5);
    assert_eq!(KeepLoaded::ALL.map(|k| k.label()), ["2 min", "5 min", "15 min", "always"]);
    assert_eq!(KeepLoaded::ALL.map(|k| k.idle_secs()), [Some(120), Some(300), Some(900), None]);
    for k in KeepLoaded::ALL {
        assert_eq!(KeepLoaded::parse(k.word()), Some(k));
        assert_eq!(KeepLoaded::parse(k.label()), Some(k));
    }
    assert_eq!(KeepLoaded::parse(" 15 minutes\n"), Some(KeepLoaded::Min15));
    assert_eq!(KeepLoaded::parse("2m"), Some(KeepLoaded::Min2));
    assert_eq!(KeepLoaded::parse("ALWAYS"), Some(KeepLoaded::Always));
    for bad in ["", "3", "0", "never", "15 hours", "-5"] {
        assert_eq!(KeepLoaded::parse(bad), None, "{bad:?}");
    }
    assert!(KeepLoaded::Min5.sentence().contains("after 5 min without use"));
    assert!(KeepLoaded::Always.sentence().contains("stay in memory"));
}

#[test]
fn the_choice_is_kept_in_a_file_and_a_missing_or_broken_file_is_five_minutes() {
    let root = iyakki_testkit::TestRoot::new("lemonade-keep-loaded");
    // a folder that is not there yet: the first choice makes it
    let dir = root.join("data");
    assert_eq!(keep_loaded(&dir), KeepLoaded::Min5);
    for k in KeepLoaded::ALL {
        set_keep_loaded(&dir, k).unwrap();
        assert_eq!(keep_loaded(&dir), k);
    }
    std::fs::write(dir.join("lemonade-keep-loaded"), "seven").unwrap();
    assert_eq!(keep_loaded(&dir), KeepLoaded::Min5);
}

#[test]
fn the_loaded_models_are_read_with_type_claimed_device_backend_and_last_use() {
    let l = parse_loaded(&health());
    assert_eq!(l.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Whisper-Tiny", "kokoro-v1", "Qwen3-VL-4B-Instruct-GGUF"]);
    let q = qwen(&l);
    assert_eq!((q.device.as_str(), q.backend.as_deref(), q.last_use, q.busy), ("gpu", Some("cuda"), Some(3574580), false));
    assert_eq!(l[0].backend.as_deref(), Some("vulkan"));
    assert_eq!((l[1].device.as_str(), l[1].backend.as_deref()), ("cpu", Some("cpu")));
    // a streaming answer is busy; an answer without the list is no model; an entry without a name is skipped
    let busy = parse_loaded(&json!({"all_models_loaded":[{"model_name":"m","is_busy":false,"is_streaming":true},{"type":"llm"}]}));
    assert_eq!(busy.len(), 1);
    assert!(busy[0].busy && busy[0].backend.is_none() && busy[0].last_use.is_none());
    assert!(parse_loaded(&json!({"status":"ok"})).is_empty());
}

#[test]
fn a_model_is_unloaded_after_the_chosen_minutes_without_use_and_never_while_busy() {
    let l = parse_loaded(&health());
    let mut w = IdleWatch::default();
    assert!(w.tick(1000, &l, KeepLoaded::Min5).is_empty(), "first seen: the time starts now, whatever Lemonade's own clock says");
    assert!(w.tick(1299, &l, KeepLoaded::Min5).is_empty(), "299 s is not 5 minutes");
    // the chat model was used (its last_use moved): its time starts again; the two speech models are due
    let mut used = l.clone();
    used[2].last_use = Some(4000000);
    assert_eq!(w.tick(1300, &used, KeepLoaded::Min5), ["Whisper-Tiny", "kokoro-v1"]);
    // they are gone from Lemonade now; the chat model is due 300 s after its use was seen
    let only = vec![used[2].clone()];
    assert!(w.tick(1599, &only, KeepLoaded::Min5).is_empty());
    // busy at the moment it would be due: not unloaded, and the time starts again
    let mut busy = only.clone();
    busy[0].busy = true;
    assert!(w.tick(1600, &busy, KeepLoaded::Min5).is_empty());
    assert!(w.tick(1899, &only, KeepLoaded::Min5).is_empty());
    assert_eq!(w.tick(1900, &only, KeepLoaded::Min5), ["Qwen3-VL-4B-Instruct-GGUF"]);
    // loaded again later: a new time, not the old one
    assert!(w.tick(5000, &only, KeepLoaded::Min5).is_empty());
}

#[test]
fn always_unloads_nothing_and_a_shorter_choice_counts_the_time_already_idle() {
    let l = parse_loaded(&health());
    let mut w = IdleWatch::default();
    assert!(w.tick(0, &l, KeepLoaded::Always).is_empty());
    assert!(w.tick(100_000, &l, KeepLoaded::Always).is_empty());
    assert_eq!(w.tick(100_001, &l, KeepLoaded::Min15).len(), 3, "idle since 0: due at once when the person chooses 15 min");
    let mut w = IdleWatch::default();
    w.tick(0, &l, KeepLoaded::Min15);
    assert!(w.tick(130, &l, KeepLoaded::Min15).is_empty());
    assert_eq!(w.tick(131, &l, KeepLoaded::Min2).len(), 3);
}

#[test]
fn the_card_is_reached_only_when_lemonade_read_its_memory() {
    assert_eq!(reached_card(&info_not_reached()), Some(false));
    assert_eq!(reached_card(&info_reached()), Some(true));
    assert_eq!(reached_card(&json!({"devices":{"amd_gpu":[{"name":"x","vram_gb":0.5}]}})), None);
    assert_eq!(reached_card(&json!({"devices":{"nvidia_gpu":[{"available":false,"name":"x","vram_gb":8.0}]}})), None, "a card that is not available is no card");
    assert_eq!(nvidia_cards(&info_reached()), [Card { name: "NVIDIA GeForce RTX 4070 Laptop GPU".into(), vram_mib: Some(8188) }]);
    assert_eq!(nvidia_cards(&info_not_reached())[0].vram_mib, None);
}

#[test]
fn after_a_start_lemonade_is_restarted_once_when_it_did_not_reach_the_card_and_left_alone_on_cpu_or_without_the_driver() {
    use crate::gpu_steps::Compute;
    match after_start(Compute::Gpu, true, &info_not_reached()) {
        AfterStart::Restart(why) => assert!(why.contains("RTX 4070") && why.contains("device plugin") && why.contains("RAM"), "{why}"),
        other => panic!("the container without the driver must be restarted: {other:?}"),
    }
    match after_start(Compute::Gpu, true, &json!({"devices":{}})) {
        AfterStart::Restart(why) => assert!(why.contains("does not see the NVIDIA card"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(after_start(Compute::Gpu, true, &info_reached()), AfterStart::Fine("Lemonade reaches NVIDIA GeForce RTX 4070 Laptop GPU (8.0 GB)".into()));
    assert!(matches!(after_start(Compute::Cpu, true, &info_not_reached()), AfterStart::Nothing(w) if w.contains("CPU")));
    assert!(matches!(after_start(Compute::Gpu, false, &info_not_reached()), AfterStart::Nothing(w) if w.contains("not installed")));
}

#[test]
fn the_line_says_on_gpu_with_the_card_or_in_ram_and_never_believes_cuda_without_the_card() {
    let q = qwen(&parse_loaded(&health()));
    let l = parse_loaded(&health());
    assert_eq!(where_line(&q, Some(3379), &nvidia_cards(&info_reached())), "on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB");
    // the case of 2026-12-20: Lemonade says gpu, the card was never reached
    let lie = where_line(&q, Some(3379), &nvidia_cards(&info_not_reached()));
    assert!(lie.starts_with("in RAM: about 3.3 GB") && lie.contains("did not reach the NVIDIA card"), "{lie}");
    assert!(where_line(&q, Some(3379), &[]).starts_with("in RAM: about 3.3 GB"));
    assert_eq!(where_line(&l[1], Some(330), &nvidia_cards(&info_reached())), "in RAM: about 0.3 GB");
    assert_eq!(where_line(&l[1], None, &[]), "in RAM");
    assert_eq!(where_line(&l[0], Some(75), &[]), "on GPU (vulkan, memory shared with the system): about 0.1 GB");
    assert_eq!(where_line(&q, None, &nvidia_cards(&info_reached())), "on GPU: NVIDIA GeForce RTX 4070 Laptop GPU (8.0 GB)");
}

#[test]
fn the_fit_says_whole_part_with_a_percent_or_unknown() {
    let card = nvidia_cards(&info_reached()).remove(0);
    let (f, s) = fit("Qwen3-VL-4B", Some(3379), &card);
    assert_eq!(f, Fit::Whole);
    assert!(s.contains("3.5 GB") && s.contains("8.0 GB") && s.contains("fits on the card"), "{s}");
    let (f, s) = fit("Big-30B", Some(18_000), &card);
    assert_eq!(f, Fit::Part(44));
    assert!(s.contains("about 44% goes on the card") && s.contains("rest stays in RAM"), "{s}");
    assert_eq!(fit("m", Some(8188 - 200), &card).0, Fit::Whole, "exactly the card's memory still fits");
    assert_eq!(fit("m", Some(8188 - 199), &card).0, Fit::Part(99));
    assert_eq!(fit("m", None, &card).0, Fit::Unknown);
    assert_eq!(fit("m", Some(10), &Card { name: "c".into(), vram_mib: None }).0, Fit::Unknown);
}

#[test]
fn the_status_names_every_loaded_model_its_place_and_the_setting() {
    let l = parse_loaded(&health());
    let sizes: BTreeMap<String, u64> = [("Qwen3-VL-4B-Instruct-GGUF".to_string(), 3379u64)].into_iter().collect();
    let s = status_text(&l, &sizes, &nvidia_cards(&info_reached()), KeepLoaded::Min5);
    assert!(s.contains("Qwen3-VL-4B-Instruct-GGUF (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB."), "{s}");
    assert!(s.contains("kokoro-v1 (tts) is in RAM."), "{s}");
    assert!(s.ends_with("Keep the model loaded: 5 min. A model leaves memory after 5 min without use and loads again by itself on the next use."), "{s}");
    let none = status_text(&[], &sizes, &[], KeepLoaded::Always);
    assert!(none.starts_with("No model is loaded in Lemonade") && none.contains("Keep the model loaded: always."), "{none}");
}

#[test]
fn the_next_choice_goes_round_the_four_times() {
    assert_eq!(KeepLoaded::Min2.next(), KeepLoaded::Min5);
    assert_eq!(KeepLoaded::Min5.next(), KeepLoaded::Min15);
    assert_eq!(KeepLoaded::Min15.next(), KeepLoaded::Always);
    assert_eq!(KeepLoaded::Always.next(), KeepLoaded::Min2);
}

#[test]
fn there_is_one_line_per_loaded_model_and_the_status_is_made_of_them() {
    let l = parse_loaded(&health());
    let sizes: BTreeMap<String, u64> = [("Qwen3-VL-4B-Instruct-GGUF".to_string(), 3379u64)].into_iter().collect();
    let cards = nvidia_cards(&info_reached());
    let lines = model_lines(&l, &sizes, &cards);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2], "Qwen3-VL-4B-Instruct-GGUF (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 3.3 GB of 8.0 GB.");
    assert_eq!(lines[1], "kokoro-v1 (tts) is in RAM.");
    let s = status_text(&l, &sizes, &cards, KeepLoaded::Min5);
    assert!(lines.iter().all(|x| s.contains(x.as_str())), "{s}");
    assert!(model_lines(&[], &sizes, &cards).is_empty());
}

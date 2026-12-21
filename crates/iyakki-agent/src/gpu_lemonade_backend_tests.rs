use super::*;

const MODELS: &str = r#"{"data":[{"id":"nomic-embed","downloaded":true,"labels":["embeddings"],"size":0.3},{"id":"Qwen-not-here","downloaded":false,"size":4.0},{"id":"Gemma-3-4b-it-GGUF","downloaded":true,"labels":["vision"],"size":3.3}]}"#;

fn model(mib: Option<u64>) -> Model {
    Model { id: "Gemma-3-4b-it-GGUF".into(), size_mib: mib }
}
fn card(mib: u64) -> Card {
    Card { name: "NVIDIA GeForce MX570 A".into(), total_mib: mib }
}

#[test]
fn the_model_is_the_first_downloaded_chat_model_with_its_size_in_mib() {
    let m = pick_model(MODELS).unwrap();
    assert_eq!(m.id, "Gemma-3-4b-it-GGUF");
    assert_eq!(m.size_mib, Some((3.3f64 * 1024.0) as u64));
    assert_eq!(pick_model(r#"{"data":[{"id":"x","downloaded":false}]}"#), None);
    assert_eq!(pick_model("not json"), None);
    assert_eq!(pick_model(r#"{"data":[{"id":"x"}]}"#).unwrap().size_mib, None);
}

#[test]
fn cuda_is_chosen_when_the_card_holds_the_model_vulkan_when_it_does_not_and_only_vulkan_installed_gives_vulkan() {
    let (b, why) = choose(Some(&card(4096)), true, true, &model(Some(3379))).unwrap();
    assert_eq!(b, Backend::Cuda);
    assert!(why.contains("fits") && why.contains("4096"), "{why}");
    let (b, why) = choose(Some(&card(4096)), true, true, &model(Some(6000))).unwrap();
    assert_eq!(b, Backend::Vulkan);
    assert!(why.contains("too much for the card"), "{why}");
    // no Vulkan item to fall to: CUDA is still tried, and the sentence says it may not fit
    let (b, why) = choose(Some(&card(4096)), true, false, &model(Some(6000))).unwrap();
    assert_eq!(b, Backend::Cuda);
    assert!(why.contains("may not fit"), "{why}");
    // unknown sizes and cards
    assert_eq!(choose(Some(&card(4096)), true, true, &model(None)).unwrap().0, Backend::Cuda);
    assert_eq!(choose(None, true, false, &model(None)).unwrap().0, Backend::Cuda);
    let (b, why) = choose(None, false, true, &model(Some(100))).unwrap();
    assert_eq!((b, why.as_str()), (Backend::Vulkan, "only the Vulkan item is installed"));
    assert!(choose(None, false, false, &model(None)).is_none());
}

#[test]
fn the_card_is_read_back_from_the_detail_the_nvidia_step_keeps() {
    let c = card_from_detail("driver 595.99.02 \u{b7} NVIDIA GeForce MX570 A, 4096 MiB \u{b7} pods request nvidia.com/gpu").unwrap();
    assert_eq!((c.name.as_str(), c.total_mib), ("NVIDIA GeForce MX570 A", 4096));
    assert_eq!(card_from_detail("driver 595.99.02 \u{b7} pods request nvidia.com/gpu"), None);
}

#[test]
fn the_log_names_the_backend_by_its_last_llamacpp_path() {
    let log = "x\nStarting llamacpp/vulkan/llama-server -m a\nlater\nStarting llamacpp/cuda/llama-server -m a\nready\n";
    assert_eq!(backend_in_log(log).as_deref(), Some("cuda"));
    assert_eq!(backend_in_log("nothing here"), None);
}

#[test]
fn removing_sets_the_backend_back_to_auto_once_lemonade_answers_and_says_so_when_it_never_does() {
    use std::sync::Mutex;
    let calls: Mutex<Vec<String>> = Mutex::new(vec![]);
    let health_fails = Mutex::new(2u32);
    let up = |m: &str, u: &str, _h: &[(String, String)], b: &[u8]| -> Result<iyakki_proxy::UpstreamResponse, String> {
        calls.lock().unwrap().push(format!("{m} {u} {}", String::from_utf8_lossy(b)));
        if u.ends_with("/health") {
            let mut f = health_fails.lock().unwrap();
            if *f > 0 {
                *f -= 1;
                return Err("refused".into());
            }
        }
        Ok(iyakki_proxy::UpstreamResponse { status: 200, body: b"{}".to_vec() })
    };
    let mut slept = 0;
    let said = reset_backend(&up, "http://127.0.0.1:13305", &mut |_| slept += 1, 10).unwrap();
    assert!(said.contains("default"), "{said}");
    assert_eq!(slept, 2);
    let c = calls.lock().unwrap().clone();
    assert!(c.iter().any(|l| l.starts_with("POST http://127.0.0.1:13305/internal/set") && l.contains(r#""backend":"auto""#)), "{c:?}");
    let dead = |_: &str, _: &str, _: &[(String, String)], _: &[u8]| -> Result<iyakki_proxy::UpstreamResponse, String> { Err("refused".into()) };
    let e = reset_backend(&dead, "http://x", &mut |_| {}, 3).unwrap_err();
    assert!(e.contains("did not answer"), "{e}");
}

#[test]
fn the_log_names_the_backend_in_the_form_lemonade_2026_42_1_writes_too() {
    // KI-45702: the real Lemonade logs `Using LlamaCpp Backend: cuda`, not the path; the Deployment variable is ignored and must not matter.
    let real = "LEMONADE_LLAMACPP=cuda\n[Info] Using LlamaCpp Backend: cuda\n[Info] Options changed, reloading model\n[Info] Using LlamaCpp Backend: vulkan\n";
    assert_eq!(backend_in_log(real).as_deref(), Some("vulkan"));
    assert_eq!(backend_in_log("a\nUsing LlamaCpp Backend: cuda\nready\n").as_deref(), Some("cuda"));
    assert_eq!(backend_in_log("using llamacpp backend: CUDA \n").as_deref(), Some("cuda"));
    // both forms in one log: the later line wins
    assert_eq!(backend_in_log("Starting llamacpp/vulkan/llama-server\nUsing LlamaCpp Backend: cuda\n").as_deref(), Some("cuda"));
    assert_eq!(backend_in_log("Starting llamacpp/cuda/llama-server\nUsing LlamaCpp Backend: vulkan\n").as_deref(), Some("vulkan"));
    // the variable alone names no started backend
    assert_eq!(backend_in_log("LEMONADE_LLAMACPP=cuda\n"), None);
}

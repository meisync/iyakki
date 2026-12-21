//! Lane picfwd (KI-34900, KI-35000): the host the device runs (`ChatWindowHost`) hands the picture reads on to the services host. Runs on any host (no socket).
use std::sync::Arc;

use iyakki_agent::chat::{ChatBackend, Message};
use iyakki_agent::embedassist::{AssistantHost, ServicesHost};
use iyakki_agent::services::Services;
use iyakki_sec::policy::Role;

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}
struct NoModel;
impl ChatBackend for NoModel {
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("no model in this test".into())
    }
}

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"30\"><rect width=\"40\" height=\"30\" fill=\"#c33\"/></svg>";

// Written before the fix; red: the window host did not hand on `pictures_offered`, `fetch_picture` and `read_local_picture`, so the trait defaults (no, none, none)
// answered on the device: the log said `local asked <name>` then `local not offered <name>` and no picture was drawn.
#[test]
fn the_window_host_offers_pictures_and_reads_a_local_one_like_the_services_host() {
    for window in [false, true] {
        let d = iyakki_agent::testdir::short("iyakki-picfwd", if window { "w" } else { "b" });
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let svc = Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        let folder = svc.dir().join("assistant-work").join("ann").join("chat");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("drawing.svg");
        std::fs::write(&file, SVG).unwrap();
        let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| Role::User.template()));
        let mk = || ServicesHost { services: svc.clone(), chat: Arc::new(NoModel), policy_of: policy_of.clone() };
        let bare_offered = AssistantHost::pictures_offered(&mk(), "ann");
        let host: Arc<dyn AssistantHost> = if window { iyakki_compose::chat_window_host_for_tests(mk()) } else { Arc::new(mk()) };
        assert!(bare_offered, "the services host offers pictures");
        assert_eq!(host.pictures_offered("ann"), bare_offered, "window={window}");
        let got = host.read_local_picture("ann", file.to_str().unwrap());
        let Some(Ok(p)) = got else { panic!("window={window}: the local picture was not read: {got:?}") };
        assert_eq!(p.content_type, "image/svg+xml");
        assert_eq!(p.bytes, SVG.as_bytes());
        assert!(matches!(host.read_local_picture("", file.to_str().unwrap()), Some(Err(_))), "window={window}: nobody signed in is a sentence");
        assert!(host.fetch_picture("", "https://example.org/x.png").is_some(), "window={window}: the fetch is the services host's, not the default none");
        let _ = std::fs::remove_dir_all(&d);
    }
}

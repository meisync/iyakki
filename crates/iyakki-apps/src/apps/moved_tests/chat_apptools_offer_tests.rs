// F-SDK-8200: the chat tools of the person's switch for the open apps' tools, `app_tools_offer_status` (free) and `app_tools_offer_set` (asks). Written
// before the tools (red first). They write the core's app data key the shell reads (`shell/app-tools-offer`), for the signed-in person only.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_chatrun::apps::chat_settings::{arg_bool, no_args, Entry, Env};
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_settings_assistant::entries;

use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_core_api::Core;
use iyakki_core_fake::FakeCore;
use iyakki_shared::agent::Tools;
use iyakki_shared::settingstools::SettingsTools;
use std::sync::Arc;

struct NoTools;
impl Tools for NoTools {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }
    fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
        name.to_string()
    }
}

#[test]
fn the_status_is_free_the_switch_asks_and_it_writes_the_key_the_shell_reads_for_this_person_only() {
    let mut cx = crate::apps::tests::cx_with_admin_store("app-tools-offer-chat");
    let core = Arc::new(FakeCore::new());
    cx.core = core.clone();
    let user = cx.session.user.clone();
    let env = Env { dir: cx.data_dir().to_path_buf(), user: user.clone(), admin: true, settings: cx.settings(), audit: Arc::new(|_, _| {}) };
    let t = SettingsTools::new(Arc::new(NoTools), true, entries(&crate::apps::chat_port::CxChat(&cx), &env));
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n}")).risk;
    assert_eq!(risk("app_tools_offer_status"), Risk::Safe);
    assert_eq!(risk("app_tools_offer_set"), Risk::Ask);
    assert!(t.call("app_tools_offer_status", &json!({})).unwrap().contains("offered (on)"), "on when never set");
    assert!(t.call("app_tools_offer_set", &json!({"on": false})).unwrap().contains("not offered"));
    assert_eq!(core.app_data().get(&user, "shell", "app-tools-offer").as_deref(), Some("off"), "the key the shell reads");
    assert_eq!(core.app_data().get("someone-else", "shell", "app-tools-offer"), None, "another person's switch is untouched");
    assert!(t.call("app_tools_offer_status", &json!({})).unwrap().contains("not offered (off)"));
    assert!(t.call("app_tools_offer_set", &json!({"on": true})).unwrap().contains("offered"));
    assert_eq!(core.app_data().get(&user, "shell", "app-tools-offer").as_deref(), Some("on"));
    assert!(t.call("app_tools_offer_set", &json!({"on": "yes"})).is_err());
    assert!(t.describe("app_tools_offer_set", &json!({"on": false})).contains("off"));
}

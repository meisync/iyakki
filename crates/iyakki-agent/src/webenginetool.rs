//! The chat tool `web_engine_status` (F-SDK-1414, `docs/development/WEB-ENGINE-SERVED-PLAN.md`): read-only. It says whether the full web engine is
//! offered on this machine, why not when it is not, how many pages the person has open in it now, and the engine's name and version as the
//! helper said them. It never says an address, a title, a page or a script, and it never starts, closes or changes anything; opening a page stays
//! with `browser_open` and its approval.

use iyakki_agent_api::EngineStatus;
use iyakki_sec::policy::{App, Policy};
use serde_json::json;

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const NAME: &str = "web_engine_status";

pub fn is_tool(name: &str) -> bool {
    name == NAME
}

/// Offered to the accounts that have the BROWSER app.
pub fn defs(p: &Policy) -> Vec<ToolDef> {
    if !p.apps.contains(&App::Browser) {
        return Vec::new();
    }
    vec![ToolDef {
        spec: ToolSpec { name: NAME.into(), description: "Say whether the full web engine (the browser that runs real web pages) is available on this computer, why not when it is not, how many pages you have open in it now, and which engine and version it is. Read-only: it never shows an address or a page and changes nothing.".into(), schema: json!({"type": "object", "properties": {}, "required": []}) },
        risk: Risk::Safe,
        untrusted: false,
    }]
}

pub fn describe(name: &str) -> Option<String> {
    is_tool(name).then(|| "look at the state of the full web engine".to_string())
}

/// The sentence the tool answers with.
pub fn words(s: &EngineStatus) -> String {
    if !s.offered {
        return match &s.why_not {
            Some(w) => format!("The full web engine is not available on this computer: {w}"),
            None => format!("The full web engine is not available on this computer: {}", iyakki_shared::webengine::NOT_INSTALLED),
        };
    }
    let pages = match s.pages {
        0 => "You have no page open in it now.".to_string(),
        1 => "You have 1 page open in it now.".to_string(),
        n => format!("You have {n} pages open in it now."),
    };
    let engine = match &s.engine {
        Some((n, v)) => format!(" Engine: {n} {v}."),
        None => " The engine's name is not known yet (no page was opened since this computer started).".to_string(),
    };
    format!("The full web engine is available. {pages}{engine}")
}

/// F-SDK-9973: [`words`], and when the engine is not offered, the sentence for the image variant that fits this machine (none when the advice says the helper is there).
pub fn words_with_advice(s: &EngineStatus, advice: iyakki_shared::webengine::EngineAdvice) -> String {
    let w = words(s);
    if s.offered || advice == iyakki_shared::webengine::EngineAdvice::Installed {
        return w;
    }
    format!("{w} {}", iyakki_shared::webengine::advice_sentence(advice))
}

/// The advice for this machine: the product name the firmware (or the device tree) reports and whether the helper program is in the image.
fn machine_advice() -> iyakki_shared::webengine::EngineAdvice {
    let read = |p: &str| std::fs::read_to_string(p).ok();
    let aarch64 = cfg!(target_arch = "aarch64");
    let product = if aarch64 { read("/proc/device-tree/model") } else { read("/sys/class/dmi/id/product_name") }.unwrap_or_default();
    iyakki_shared::webengine::machine_advice_for(&product, aarch64, std::path::Path::new(crate::webengine::HELPER_IMAGE))
}

pub fn call(name: &str, user: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
    if !is_tool(name) {
        return Err(format!("unknown tool {name}"));
    }
    let s = crate::webengine_host::status_of(user);
    // names and counts only
    audit("web_engine_status", &format!("offered={} pages={}", s.offered, s.pages));
    Ok(words_with_advice(&s, machine_advice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_sec::policy::Role;

    #[test]
    fn the_tool_is_read_only_offered_to_the_browser_apps_and_says_only_counts_and_names() {
        let p = Policy::resolve(Role::User, &Default::default());
        let d = defs(&p);
        assert_eq!(d.len(), usize::from(p.apps.contains(&App::Browser)));
        assert!(d.iter().all(|t| t.risk == Risk::Safe && t.spec.name == NAME));
        let mut none = p.clone();
        none.apps.clear();
        assert!(defs(&none).is_empty());
        assert_eq!(describe(NAME).as_deref(), Some("look at the state of the full web engine"));
        assert_eq!(describe("browser_open"), None);
        let off = words(&EngineStatus { offered: false, why_not: Some("not here".into()), pages: 3, engine: None });
        assert!(off.contains("not available") && off.contains("not here") && !off.contains('3'), "{off}");
        let on = words(&EngineStatus { offered: true, why_not: None, pages: 2, engine: Some(("wpe".into(), "2.4".into())) });
        assert!(on.contains("2 pages") && on.contains("wpe 2.4"), "{on}");
        assert!(words(&EngineStatus { offered: true, why_not: None, pages: 1, engine: None }).contains("1 page open"));
    }

    #[test]
    fn a_call_reads_the_status_of_the_asking_person_and_audits_names_and_counts() {
        let seen = std::sync::Mutex::new(Vec::new());
        let out = call(NAME, "web-status-test-person", &|e, d| seen.lock().unwrap().push(format!("{e} {d}"))).unwrap();
        assert!(out.starts_with("The full web engine"), "{out}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].starts_with("web_engine_status offered="), "{seen:?}");
        assert!(call("other", "x", &|_, _| {}).is_err());
    }

    /// F-SDK-9973: when the engine is not offered, the answer also says which image variant fits this machine; when it is offered it says nothing more.
    #[test]
    fn a_missing_engine_is_answered_with_the_variant_that_fits_this_machine() {
        use iyakki_shared::webengine::EngineAdvice;
        let off = EngineStatus { offered: false, why_not: Some("not here".into()), pages: 0, engine: None };
        let mac = words_with_advice(&off, EngineAdvice::MacWeb);
        assert!(mac.contains("not here") && mac.contains("macweb"), "{mac}");
        assert!(words_with_advice(&off, EngineAdvice::Rpi5Web).contains("rpi5web"));
        assert_eq!(words_with_advice(&off, EngineAdvice::Installed), words(&off), "nothing to add for a machine that has the helper");
        let on = EngineStatus { offered: true, why_not: None, pages: 1, engine: None };
        assert_eq!(words_with_advice(&on, EngineAdvice::MacWeb), words(&on));
    }
}

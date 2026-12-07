//! The chat tool for the stick the system runs from (KI-3943): `boot_media_status` (free, read-only) says whether the IYAKKI stick is
//! present or was pulled out, which device it is, and since when. It changes nothing; a restart after the stick returned goes through
//! the Power menu with the person's confirmation.

use iyakki_core_local::storage::bootmedia::{MediaState, Reading};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;

pub const STATUS_TOOL: &str = "boot_media_status";

pub fn is_boot_media_tool(n: &str) -> bool {
    n == STATUS_TOOL
}

pub fn defs() -> Vec<ToolDef> {
    vec![ToolDef { spec: ToolSpec { name: STATUS_TOOL.into(), description: "Whether the IYAKKI stick (the boot drive the system runs from) is still plugged in, which device it is, and since when it was removed or is back. Says nothing is watched on an installed internal disk. Read-only.".into(), schema: json!({"type": "object", "properties": {}, "required": []}) }, risk: Risk::Safe, untrusted: false }]
}

pub fn describe(n: &str) -> Option<String> {
    (n == STATUS_TOOL).then(|| "look at whether the IYAKKI stick is plugged in".into())
}

/// The words for a reading (None: nothing is watched).
pub fn say(r: Option<&Reading>) -> String {
    let Some(r) = r else { return "The boot stick is not watched: the system is installed on an internal disk, or nothing runs from a removable drive.".into() };
    match r.state {
        MediaState::Present => format!("The IYAKKI stick is present (device {}).{}", r.dev, if r.returned > 0 { format!(" It went away and came back {} time(s) and the system carried on.", r.returned) } else { String::new() }),
        MediaState::Gone => format!("The IYAKKI stick (device {}) was removed at uptime {} s. Plug it back in; until then the system may stop responding, so do not sign in or save work.", r.dev, r.since),
        MediaState::BackNeedsRestart => format!("The IYAKKI stick (device {}) is back since uptime {} s, but the running system cannot pick it up again. The system needs a restart: use the Power menu, the person confirms there.", r.dev, r.since),
    }
}

pub fn call(n: &str, _args: &Value) -> Result<String, String> {
    if n != STATUS_TOOL {
        return Err(format!("unknown tool {n}"));
    }
    Ok(say(iyakki_core_local::storage::bootmedia::current().as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(state: MediaState) -> Reading {
        Reading { state, since: 120, dev: "sda2".into(), note: "n".into(), returned: 0 }
    }

    #[test]
    fn the_tool_is_free_and_read_only() {
        let d = defs();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].spec.name, "boot_media_status");
        assert!(matches!(d[0].risk, Risk::Safe));
        assert!(is_boot_media_tool("boot_media_status") && !is_boot_media_tool("other"));
        assert!(describe("boot_media_status").is_some());
    }

    #[test]
    fn it_says_present_gone_back_and_not_watched_in_plain_words() {
        assert!(say(None).contains("not watched"));
        let p = say(Some(&r(MediaState::Present)));
        assert!(p.contains("present") && p.contains("sda2"), "{p}");
        let g = say(Some(&r(MediaState::Gone)));
        assert!(g.contains("removed") && g.contains("120") && g.contains("Plug"), "{g}");
        let b = say(Some(&r(MediaState::BackNeedsRestart)));
        assert!(b.contains("back") && b.contains("restart") && b.contains("Power"), "{b}");
    }

    #[test]
    fn an_unknown_name_is_refused() {
        assert!(call("nope", &json!({})).is_err());
    }
}

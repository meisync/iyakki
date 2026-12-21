//! `iyakki dev setup` (F-DEVMODE-47): the Store's Setup items through the core. `list`, `status ITEM` and `log ITEM [--lines N]` only look
//! (scope debug); `install ITEM`, `repair ITEM` and `stop ITEM` change the machine (scope config, an administrator account). `install` and
//! `repair` first ask for the approval on the device's own screen (the `setup` card), like `shell` and `reboot`. Everything runs in the core,
//! as the installer jobs of the Store: the jobs list and the log are the ones a person sees there.

use serde_json::Value;

use super::cli::Args;
use super::client::DevClient;

pub const USAGE: &str = "  setup list | status ITEM | install ITEM | log ITEM [--lines N] | stop ITEM | repair ITEM    the Store's Setup items through the core (list, status and log: scope debug; install, repair and stop: scope config, an administrator; install and repair ask for the approval on the device's screen)";

/// Returns `Some(result)` when `cmd` is `setup`.
pub(super) fn run(cmd: &str, args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    if cmd != "setup" {
        return None;
    }
    Some(connect().and_then(|c| setup(&c, args, out)))
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

fn setup(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let verb = args.pos.get(1).map(String::as_str).ok_or("usage: iyakki dev setup list | status ITEM | install ITEM | log ITEM | stop ITEM | repair ITEM")?;
    let item = args.pos.get(2).map(String::as_str);
    let need = || item.ok_or_else(|| format!("usage: iyakki dev setup {verb} ITEM (the id from `iyakki dev setup list`)"));
    match verb {
        "list" => {
            let v = c.call("GET", "/v1/dev/setup/list", &[], b"")?;
            for i in v["items"].as_array().into_iter().flatten() {
                out(&text(i, "line"));
            }
            Ok(())
        }
        "status" => {
            let v = c.call("GET", "/v1/dev/setup/status", &[("item", need()?)], b"")?;
            out(&text(&v, "line"));
            Ok(())
        }
        "log" => {
            let lines = args.get("--lines").unwrap_or("60").to_string();
            let v = c.call("GET", "/v1/dev/setup/log", &[("item", need()?), ("lines", &lines)], b"")?;
            out(&text(&v, "log"));
            Ok(())
        }
        "stop" => {
            let v = c.call("POST", "/v1/dev/setup/stop", &[("item", need()?)], b"")?;
            out(&text(&v, "message"));
            Ok(())
        }
        "install" | "repair" => {
            let item = need()?;
            // the approval on the device's own screen first (a person, or the computer's trust level)
            super::cli_adb::ask_grant(c, "setup", 1, false, &format!("{verb} {item}"), 125, out)?;
            let v = c.call("POST", &format!("/v1/dev/setup/{verb}"), &[("item", item)], b"")?;
            out(&text(&v, "message"));
            Ok(())
        }
        other => Err(format!("unknown setup command {other:?}: list, status, install, log, stop, repair")),
    }
}

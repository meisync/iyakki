//! The diagnosis commands of `iyakki dev`: `kube`, `state`, `inbox`, `diag`, and the scope list of `whoami`. Each is one signed request;
//! the device decides what is allowed (scope, verbs, secrets), so nothing here can be talked past.

use serde_json::json;

use super::cli::Args;
use super::client::DevClient;
use super::scopes::Scope;

pub const USAGE: &str = "  kube get|describe|logs|top|events|api-resources|version|auth can-i ...   look at the dev cluster, read-only (scope kube; Secrets blocked)
  kube apply|create|delete|run|wait|reveal ..., kube mine get|logs ...   work in YOUR namespace dev-<this computer> (scope kube:write; see `kube help`)
  state [--json]                      what the screen shows: app, page, focused field, texts and the buttons (scope debug; secret fields hidden)
  steps FILE.json [-o DIR]            run a step file of the SDK test interface against this device: tap, type, key, wait, expect-text, expect-control, screenshot, dump-tree; prints a numbered PASS/FAIL list, exit 1 on a failure (scopes debug and input)
  input click \"LABEL\"                 press the button called LABEL (scope input; never over a secret field)
  inbox [--bodies] [--json]           the inbox: counts by kind and source, titles (bodies need the scope files:system)
  flows assist [--flow ID] [--json]   what the flow-fixing agent did: switches, suggestions waiting, the watched version, counters, the Activity log (scope debug)
  touch probe [--seconds N]           the core counts what the touch panel sends for N seconds (default 10, 1 to 30): reports, events, interrupts, two feature reads, and a verdict in plain words; read only (scope debug)
  phone probe [--phone NAME|ADDRESS]  the core asks a paired phone what it offers (message access, hands-free, phone book: RFCOMM channels and profile versions) and tries the first message of each, read only: it never sends, dials or answers, and prints counts only (scope debug)
  pad trace [--json]                  the last 64 decisions about a sweep on the touchpad or the touch screen, oldest first: time, fingers, direction, travel, and 'turned the page' or 'ignored: <reason>'; read only (scope debug)
  work status [ID] | digest | watch [--since N] [--json]   the fleet's work as the master sees it: one item, the counts and hosts, or the changes since a cursor (scope debug; read only; this computer must be the work master)
  work assign FILE.json | cancel ID | pause ID | resume ID | plan propose FILE.json | plan accept ID | plan reject ID | kill on|off   change the fleet's work (scope work, an administrator grants it on the device; the file is read here and never printed; a shell command also needs the shell scope)
  pads -o FILE                        save the kernel's lists of the machine's pins (GPIO lines in use, every pad's configuration registers) into FILE, to compare two states with `diff`; read only (scope debug, administrator)
  acpi dump -o DIR                    save the firmware's ACPI code tables (DSDT and the SSDTs) into DIR as NAME.aml, to disassemble here with `iasl -d`; read only (scope debug, administrator)
  diag [-o FILE]                      one bundle: version, uptime, memory, disks, network, cluster, audit tail, recent errors, sound (scope debug)";

/// `args` raw (`kube` and what follows, without `--device X` / `--home X`, which belong to the CLI itself).
pub fn kube_args(raw: &[String]) -> Vec<String> {
    let at = raw.iter().position(|x| x == "kube").map_or(0, |i| i + 1);
    let mut v = Vec::new();
    let mut it = raw[at..].iter();
    while let Some(x) = it.next() {
        if x == "--device" || x == "--home" {
            it.next();
        } else if x.starts_with("--device=") || x.starts_with("--home=") {
        } else {
            v.push(x.clone());
        }
    }
    v
}

/// `--seconds N` of `touch probe`: `None` when not given; 1 to 30.
pub(super) fn probe_seconds(args: &Args) -> Result<Option<u64>, String> {
    match args.get("--seconds") {
        None => Ok(None),
        Some(t) => match t.trim().parse::<u64>() {
            Ok(n) if (1..=30).contains(&n) => Ok(Some(n)),
            _ => Err(format!("--seconds {t:?}: a whole number of seconds, 1 to 30")),
        },
    }
}

/// The answer of the probe: the lines the core wrote, then the verdict. An older device answers without them.
pub(super) fn print_probe(v: &serde_json::Value, out: &mut dyn FnMut(&str)) {
    let lines: Vec<&str> = v["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
    let verdict = v["verdict"].as_str().unwrap_or("");
    if lines.is_empty() && verdict.is_empty() {
        out("the device gave no answer to the touch probe (an older IYAKKI without `touch probe`?)");
        return;
    }
    for l in lines {
        out(l);
    }
    out(&format!("verdict: {verdict}"));
}

fn touch(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    if args.pos.get(1).map(String::as_str) != Some("probe") {
        return Err("usage: iyakki dev touch probe [--seconds N]   (N from 1 to 30, default 10; touch the screen the whole time)".into());
    }
    let secs = probe_seconds(args)?;
    let c = connect()?;
    let n = secs.unwrap_or(10);
    out(&format!("counting for {n} s: touch the screen now and keep touching it..."));
    let q = secs.map(|n| n.to_string()).unwrap_or_default();
    let v = c.call("GET", "/v1/dev/touch/probe", &[("seconds", q.as_str())], b"")?;
    print_probe(&v, out);
    Ok(())
}

/// `iyakki dev phone probe [--phone NAME|ADDRESS]`: the lines the core wrote. The exit status is 1 when a profile that the phone offers failed.
fn phone(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    if args.pos.get(1).map(String::as_str) != Some("probe") {
        return Err("usage: iyakki dev phone probe [--phone NAME|ADDRESS]   (the phone must be paired, near, and unlocked; allow message and contact access when it asks)".into());
    }
    let who = args.get("--phone").unwrap_or("").to_string();
    let c = connect()?;
    out("asking the phone (this can take up to a minute: the phone may show an access prompt, allow it)...");
    let v = c.call("GET", "/v1/dev/phone/probe", &[("phone", who.as_str())], b"")?;
    let lines: Vec<&str> = v["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
    if lines.is_empty() {
        return Err("the device gave no answer to the phone probe (an older IYAKKI without `phone probe`?)".into());
    }
    for l in &lines {
        out(l);
    }
    if lines.iter().any(|l| l.contains("FAILED")) || lines.iter().any(|l| l.starts_with("Result: 0 profiles")) {
        return Err("the phone probe found a problem (see the lines above)".into());
    }
    Ok(())
}

/// The answer of `pad trace`: the lines the device made of the shell's sweep trace. An older device answers without them.
pub(super) fn print_pad_trace(v: &serde_json::Value, json: bool, out: &mut dyn FnMut(&str)) {
    if json {
        out(&serde_json::to_string_pretty(v).unwrap_or_default());
        return;
    }
    let lines: Vec<&str> = v["lines"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
    if lines.is_empty() {
        out("the device gave no sweep trace (an older IYAKKI without `pad trace`?)");
        return;
    }
    for l in lines {
        out(l);
    }
}

/// The bytes of a table from the device's answer (`hex`), checked against the length it states.
pub(super) fn table_bytes(v: &serde_json::Value) -> Result<Vec<u8>, String> {
    let hex = v["hex"].as_str().ok_or("the device sent no table (an older IYAKKI without `acpi dump`?)")?;
    if hex.len() % 2 != 0 || v["bytes"].as_u64() != Some(hex.len() as u64 / 2) {
        return Err("the table's length does not match what the device said".into());
    }
    (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| "the table is not hex".to_string())).collect()
}

/// The pin lists of the device's answer as one text, each list under a `== name` line.
pub(super) fn pads_text(v: &serde_json::Value) -> Result<String, String> {
    let files: Vec<&serde_json::Value> = v["files"].as_array().into_iter().flatten().collect();
    if files.is_empty() {
        return Err("the device sent no pin list (an older IYAKKI without `pads`?)".into());
    }
    Ok(files.iter().map(|f| format!("== {}\n{}\n", f["name"].as_str().unwrap_or(""), f["text"].as_str().unwrap_or("").trim_end())).collect())
}

fn pads(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let Some(file) = args.get("-o") else {
        return Err("usage: iyakki dev pads -o FILE   (take one with the device in each state, then `diff` them)".into());
    };
    let text = pads_text(&connect()?.call("GET", "/v1/dev/pads", &[], b"")?)?;
    std::fs::write(file, &text).map_err(|e| format!("{file}: {e}"))?;
    out(&format!("Saved {file} ({} lines).", text.lines().count()));
    Ok(())
}

fn acpi(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (Some("dump"), Some(dir)) = (args.pos.get(1).map(String::as_str), args.get("-o")) else {
        return Err("usage: iyakki dev acpi dump -o DIR   (saves DSDT.aml and SSDTn.aml; then `iasl -d DIR/*.aml`)".into());
    };
    let c = connect()?;
    let list = c.call("GET", "/v1/dev/acpi/table", &[], b"")?;
    let names: Vec<String> = list["tables"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(str::to_string)).collect();
    if names.is_empty() {
        return Err("the device listed no ACPI table (an older IYAKKI without `acpi dump`?)".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    for n in &names {
        // a name is DSDT or SSDTn by the device's own rule; anything else is not written
        if !(n == "DSDT" || (n.starts_with("SSDT") && n[4..].bytes().all(|b| b.is_ascii_digit()))) {
            return Err(format!("unexpected table name {n:?}"));
        }
        let d = table_bytes(&c.call("GET", "/v1/dev/acpi/table", &[("name", n.as_str())], b"")?)?;
        let file = std::path::Path::new(dir).join(format!("{n}.aml"));
        std::fs::write(&file, &d).map_err(|e| format!("{}: {e}", file.display()))?;
        out(&format!("{} ({} bytes)", file.display(), d.len()));
    }
    Ok(())
}

fn pad(args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    if args.pos.get(1).map(String::as_str) != Some("trace") {
        return Err("usage: iyakki dev pad trace [--json]   (sweep on the pad or the touch screen first, then ask)".into());
    }
    let v = connect()?.call("GET", "/v1/dev/pad/trace", &[], b"")?;
    print_pad_trace(&v, args.has("--json"), out);
    Ok(())
}

pub(super) fn run(cmd: &str, raw: &[String], args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    Some(match cmd {
        "pad" => pad(args, connect, out),
        "acpi" => acpi(args, connect, out),
        "pads" => pads(args, connect, out),
        "kube" => kube(&kube_args(raw), connect, out),
        "state" => connect().and_then(|c| state(&c, args, out)),
        "steps" if args.has("--words") => {
            super::cli_steps::print_words(out);
            Ok(())
        }
        "steps" => connect().and_then(|c| super::cli_steps::steps(args, &c, out)),
        "inbox" => connect().and_then(|c| inbox(&c, args, out)),
        "diag" => connect().and_then(|c| diag(&c, args, out)),
        "work" => super::cli_work::run(args, connect, out),
        "touch" => touch(args, connect, out),
        "phone" => phone(args, connect, out),
        "flows" => match args.pos.get(1).map(String::as_str) {
            Some("assist") => connect().and_then(|c| flows_assist(&c, args, out)),
            _ => Err("usage: iyakki dev flows assist [--flow ID] [--json]".into()),
        },
        _ => return None,
    })
}

fn kube(a: &[String], connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    if a.is_empty() || a[0] == "help" || a[0] == "--help" {
        out(&super::kube::usage());
        out(super::cli_kubew::USAGE);
        return Ok(());
    }
    if super::cli_kubew::is_own(a) {
        return super::cli_kubew::run(a, connect, out);
    }
    // the same checks run here first: a refusal does not need the network
    super::kube::plan(a)?;
    let v = connect()?.call("POST", "/v1/dev/kube", &[], json!({ "args": a }).to_string().as_bytes())?;
    out(v["text"].as_str().unwrap_or("").trim_end_matches('\n'));
    if v["truncated"] == true {
        out("(the answer was cut)");
    }
    match v["code"].as_i64() {
        Some(0) | None => Ok(()),
        Some(c) => Err(format!("kubectl exited with {c}")),
    }
}

fn state(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let v = c.call("GET", "/v1/dev/state", &[], b"")?;
    // F-DEV-26: every text on the screen, whole, one a line (a device of an older image has no `dump`: its lines are used)
    if args.has("--text-dump") {
        let dump: Vec<String> = match v["dump"].as_array() {
            Some(d) => d.iter().filter_map(|t| t.as_str().map(str::to_string)).collect(),
            None => v["lines"].as_array().into_iter().flatten().filter_map(|l| l["text"].as_str().map(str::to_string)).collect(),
        };
        if args.has("--json") {
            out(&serde_json::to_string_pretty(&dump).unwrap_or_default());
        } else if v["text_hidden"].as_bool() == Some(true) && dump.is_empty() {
            out("(no text: a private app shows its button names only)");
        } else {
            out(&dump.join("\n"));
        }
        return Ok(());
    }
    // F-DEV-26: the controls with role, value and state, and the focused one
    if args.has("--widgets") {
        out(&serde_json::to_string_pretty(&serde_json::json!({ "focus": v["focus"], "widgets": v["widgets"] })).unwrap_or_default());
        return Ok(());
    }
    if args.has("--json") {
        let mut v2 = v.clone();
        if let Some(o) = v2.as_object_mut() {
            o.remove("text");
        }
        out(&serde_json::to_string_pretty(&v2).unwrap_or_default());
    } else {
        out(v["text"].as_str().unwrap_or("").trim_end_matches('\n'));
    }
    Ok(())
}

fn inbox(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let bodies = args.has("--bodies");
    let v = c.call("GET", "/v1/dev/inbox", &[("bodies", if bodies { "1" } else { "0" })], b"")?;
    if args.has("--json") {
        out(&serde_json::to_string_pretty(&v).unwrap_or_default());
        return Ok(());
    }
    out(&format!("{} notifications, {} unread", v["total"], v["unread"]));
    let join = |k: &str, f: &str| v[k].as_array().into_iter().flatten().map(|x| format!("{} {}", x[f].as_str().unwrap_or(""), x["count"])).collect::<Vec<_>>().join(", ");
    out(&format!("by kind: {}", join("by_kind", "kind")));
    out(&format!("by source: {}", join("by_source", "source")));
    for n in v["items"].as_array().into_iter().flatten() {
        out(&format!("{} {} {:<8} {:<16} {}", super::stamp(n["time"].as_i64().unwrap_or(0)), if n["read"] == true { " " } else { "*" }, n["kind"].as_str().unwrap_or(""), n["source"].as_str().unwrap_or(""), n["title"].as_str().unwrap_or("")));
        if bodies {
            out(&format!("      {}", n["body"].as_str().unwrap_or("")));
        }
    }
    if v["total"].as_u64().unwrap_or(0) > v["shown"].as_u64().unwrap_or(0) {
        out(&format!("(the newest {} are shown)", v["shown"]));
    }
    Ok(())
}

fn flows_assist(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let v = c.call("GET", "/v1/dev/flows/assist", &[("flow", args.get("--flow").unwrap_or(""))], b"")?;
    if args.has("--json") {
        out(&serde_json::to_string_pretty(&v).unwrap_or_default());
        return Ok(());
    }
    out(&assist_text(&v));
    Ok(())
}

/// The readout as plain lines.
pub fn assist_text(v: &serde_json::Value) -> String {
    let mut l = vec![format!(
        "Assist is {} for the account; {} of {} automatic publishes used today; Matrix notice {}; agent: {}",
        if v["enabled"] == true { "ON" } else { "STOPPED" },
        v["publishes_today"], v["max_publish_per_day"], if v["matrix"] == true { "on" } else { "off" }, v["profile"].as_str().unwrap_or("")
    )];
    for f in v["flows"].as_array().into_iter().flatten() {
        let n = |k: &str| f["counters"][k].as_u64().unwrap_or(0);
        l.push(format!("{} ({}) mode {}{}{}: {} waiting, {} approved, {} auto-published, {} rejected, {} rolled back; today {} publishes, {} drafts, {} cents", f["name"].as_str().unwrap_or(""), f["flow"].as_str().unwrap_or(""), f["mode"].as_str().unwrap_or("off"), if f["paused"] == true { ", PAUSED" } else { "" }, if f["cooling"] == true { ", cooling down" } else { "" }, f["waiting"].as_array().map_or(0, Vec::len), n("approved"), n("auto_published"), n("rejected"), n("rolled_back"), n("publishes_today"), n("drafts_today"), n("cents_today")));
        if !f["watch"].is_null() {
            l.push(format!("  watching version {} (before: {})", f["watch"]["version"], f["watch"]["previous"]));
        }
        for x in f["last"].as_array().into_iter().flatten() {
            l.push(format!("  {}", x.as_str().unwrap_or("")));
        }
    }
    l.join("\n")
}

fn diag(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let v = c.call("GET", "/v1/dev/diag", &[], b"")?;
    let text = v["text"].as_str().unwrap_or("");
    match args.get("-o") {
        Some(f) => {
            std::fs::write(f, text).map_err(|e| format!("{f}: {e}"))?;
            out(&format!("Saved {f} ({} KB).", text.len().div_ceil(1024)));
        }
        None => out(text.trim_end_matches('\n')),
    }
    Ok(())
}

/// The lines `whoami` prints for the scopes: every scope, held or not, with a one-line explanation.
pub fn scope_lines(held: &[String]) -> Vec<String> {
    let mut v = vec!["Scopes (an administrator grants more on the device: Settings, Developer mode):".to_string()];
    for s in Scope::ALL {
        let on = held.iter().any(|h| h == s.id()) || (s == Scope::Power && held.iter().any(|h| h == "shell"));
        v.push(format!("  {} {:<15} {}", if on { "[x]" } else { "[ ]" }, s.id(), s.describe()));
    }
    v
}

#[cfg(test)]
mod touch_probe_tests {
    use super::*;

    fn args(a: &[&str]) -> Args {
        Args::parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    /// KI-4045: `iyakki dev acpi dump` turns the device's hex into the table's bytes and refuses an answer whose length does not match.
    #[test]
    fn a_table_comes_back_as_its_bytes_and_a_wrong_length_or_no_table_is_refused() {
        assert_eq!(table_bytes(&serde_json::json!({ "name": "DSDT", "bytes": 4, "hex": "44534454" })), Ok(b"DSDT".to_vec()));
        assert!(table_bytes(&serde_json::json!({ "bytes": 5, "hex": "44534454" })).unwrap_err().contains("length"));
        assert!(table_bytes(&serde_json::json!({ "bytes": 1, "hex": "zz" })).unwrap_err().contains("hex"));
        assert!(table_bytes(&serde_json::json!({})).unwrap_err().contains("no table"));
        let e = acpi(&args(&["acpi", "dump"]), &|| Err("no connection is made".to_string()), &mut |_| {}).unwrap_err();
        assert!(e.contains("usage: iyakki dev acpi dump -o DIR"), "{e}");
    }

    /// KI-4810: `iyakki dev pad trace` prints the device's lines as they are, says so when an older device has none, and `--json` prints the data.
    #[test]
    fn the_pad_trace_prints_the_devices_lines_or_says_that_there_are_none() {
        let v = serde_json::json!({ "reported": true, "lines": ["the last 1 pad decision(s), oldest first", "07:12:03 3 fingers right, 22% of the pad: turned the page (idle -> swiping)"], "decisions": [{ "fingers": 3 }] });
        let mut got = Vec::new();
        print_pad_trace(&v, false, &mut |l| got.push(l.to_string()));
        assert_eq!(got.len(), 2);
        assert!(got[1].starts_with("07:12:03 3 fingers right, 22% of the pad: turned the page"));
        let mut got = Vec::new();
        print_pad_trace(&serde_json::json!({}), false, &mut |l| got.push(l.to_string()));
        assert!(got[0].contains("no sweep trace"), "{got:?}");
        let mut got = Vec::new();
        print_pad_trace(&v, true, &mut |l| got.push(l.to_string()));
        assert!(got[0].contains("\"decisions\""), "{got:?}");
        // anything but `pad trace` is refused here with the usage, before any request
        let e = pad(&args(&["pad", "wipe"]), &|| Err("no connection is made".to_string()), &mut |_| {}).unwrap_err();
        assert!(e.contains("usage: iyakki dev pad trace"), "{e}");
    }

    /// KI-4045: `iyakki dev touch probe [--seconds N]`: 10 by default, 1 to 30, refused on the computer before any request.
    #[test]
    fn the_seconds_of_the_touch_probe_are_ten_by_default_one_to_thirty_and_a_bad_number_is_refused_here() {
        assert_eq!(probe_seconds(&args(&["touch", "probe"])), Ok(None));
        assert_eq!(probe_seconds(&args(&["touch", "probe", "--seconds", "7"])), Ok(Some(7)));
        assert_eq!(probe_seconds(&args(&["touch", "probe", "--seconds=30"])), Ok(Some(30)));
        for bad in ["0", "31", "x", "-1", ""] {
            let e = probe_seconds(&args(&["touch", "probe", "--seconds", bad])).unwrap_err();
            assert!(e.contains("1 to 30"), "{bad}: {e}");
        }
    }

    #[test]
    fn the_probe_prints_the_lines_of_the_answer_then_the_verdict_and_an_older_device_is_told_so() {
        let v = serde_json::json!({ "seconds": 10, "lines": ["hidraw0 ELAN2513:00 (I2C)", "events: 0"], "verdict": "No report reached hidraw and no event reached evdev in 10 s." });
        let mut out = Vec::new();
        print_probe(&v, &mut |l| out.push(l.to_string()));
        assert_eq!(out.first().map(String::as_str), Some("hidraw0 ELAN2513:00 (I2C)"));
        assert_eq!(out.last().map(String::as_str), Some("verdict: No report reached hidraw and no event reached evdev in 10 s."));
        let mut old = Vec::new();
        print_probe(&serde_json::json!({}), &mut |l| old.push(l.to_string()));
        assert!(old.join(" ").contains("no answer"), "{old:?}");
    }

    #[test]
    fn the_usage_lists_the_probe_with_its_scope() {
        assert!(USAGE.contains("touch probe [--seconds N]") && USAGE.contains("scope debug"));
        assert!(USAGE.contains("pad trace [--json]"));
        assert!(USAGE.contains("acpi dump -o DIR") && USAGE.contains("pads -o FILE"));
        let v = serde_json::json!({ "files": [{ "name": "gpio", "text": "a\nb\n" }, { "name": "pinctrl/X/pins", "text": "pin 1\n" }] });
        assert_eq!(pads_text(&v).unwrap(), "== gpio\na\nb\n== pinctrl/X/pins\npin 1\n");
        assert!(pads_text(&serde_json::json!({})).unwrap_err().contains("no pin list"));
        assert!(pads(&args(&["pads"]), &|| Err("no connection is made".to_string()), &mut |_| {}).unwrap_err().contains("usage: iyakki dev pads -o FILE"));
    }
}

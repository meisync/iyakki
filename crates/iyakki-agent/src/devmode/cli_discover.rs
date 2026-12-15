//! `iyakki dev discover [--subnet CIDR[,CIDR]] [--port N] [--json]` (also `iyakki discover`): look for IYAKKI computers on a private network, read-only
//! (F-MOB-60). Nothing is changed and nothing secret is read or sent: see `crate::discovernet` for what one look is. Pairing is a separate step that needs
//! the person at the computer.

use super::cli::Args;
use crate::discovernet;
use std::sync::atomic::AtomicBool;

pub const USAGE: &str = "  discover [--from ADDR --to ADDR | --subnet CIDR[,CIDR]] [--port N] [--json]   look for IYAKKI computers on a private network (this computer's own networks when no --subnet is given); read-only: it only reads each computer's name and certificate fingerprint; pairing still needs the person at the computer (`pair`)";

pub(super) fn run(cmd: &str, args: &Args, home: &super::client::Home, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    (cmd == "discover").then(|| discover(args, home, out))
}

fn discover(args: &Args, home: &super::client::Home, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let port = args.get("--port").map(|p| p.parse::<u16>().ok().filter(|p| *p != 0).ok_or("--port needs a port number")).transpose()?;
    // the addresses of the computers already paired are the best default (their /24), then this computer's own
    let saved: Vec<std::net::Ipv4Addr> = home.devices().iter().filter_map(|d| if d.addr.is_empty() { d.host.parse().ok() } else { d.addr.parse().ok() }).collect();
    let own = discovernet::own_addresses();
    let plan = discovernet::plan(args.get("--subnet"), args.get("--from"), args.get("--to"), &saved, &own).map_err(|e| e.sentence().to_string())?;
    let report = discovernet::run_hosts(&discovernet::TlsNet, &plan.hosts, port, &AtomicBool::new(false)).map_err(|e| e.sentence().to_string())?;
    if args.has("--json") {
        out(&discovernet::report_json(&report));
    } else {
        out(&format!("{} ({} looks).", plan.words, report.probed));
        for l in discovernet::report_lines(&report) {
            out(&l);
        }
    }
    Ok(())
}

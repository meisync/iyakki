//! `proc_owner` over the UI socket: the row that crosses the socket is redacted by the core and round-trips without loss.

use iyakki_agent_api::OwnedProc;
use iyakki_core_api::sysinfo::{DiskUse, NetUse, Proc};
use iyakki_ui_rpc::served_proc_owner::{unwire, wire};

fn row(cmd: &str, what: &str, bytes: Option<(u64, u64)>) -> OwnedProc {
    OwnedProc {
        proc: Proc { pid: 4242, ppid: 1, uid: 1000, user: "ann".into(), name: "tool".into(), cmd: cmd.into(), state: 'S', threads: 2, ticks: 7, rss: 1024, start_ticks: 9, cgroup: "/x".into() },
        owner: "ann".into(),
        what: what.into(),
        net: NetUse { connections: 1, listening: 2, udp: 3, bytes },
        disk: DiskUse { read_bytes: 5, write_bytes: 6 },
    }
}

#[test]
fn a_plain_row_round_trips() {
    for b in [None, Some((10, 20))] {
        let o = row("/usr/bin/tool --port 80", "a tool", b);
        let back = unwire(wire(&o));
        assert_eq!(back.proc.pid, 4242);
        assert_eq!(back.proc.cmd, "/usr/bin/tool --port 80");
        assert_eq!(back.net.bytes, b);
        assert_eq!(back.disk.write_bytes, 6);
        assert_eq!(back.owner, "ann");
    }
}

#[test]
fn missing_bytes_is_an_empty_list_on_the_wire() {
    assert!(wire(&row("x", "y", None)).bytes.is_empty());
    assert_eq!(wire(&row("x", "y", Some((1, 2)))).bytes, vec![(1, 2)]);
}

#[test]
fn a_secret_in_the_command_line_never_crosses() {
    let secret = "hunter2hunter2";
    let w = wire(&row(&format!("/usr/bin/tool --password={secret}"), "a tool", None));
    assert!(!w.cmd.contains(secret), "command line sent raw: {}", w.cmd);
    let w = wire(&row("/usr/bin/tool", &format!("run with token={secret}"), None));
    assert!(!w.what.contains(secret), "claim text sent raw: {}", w.what);
}

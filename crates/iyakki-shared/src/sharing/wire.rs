//! An interface as it crosses the UI socket (KI-45001): the address lists are plain text (`a.b.c.d/n`), everything else is the interface's own fields.

use serde::{Deserialize, Serialize};

use super::{IfaceInfo, LinkKind};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IfaceWire {
    pub name: String,
    pub kind: LinkKind,
    pub carrier: bool,
    pub up: bool,
    pub cidrs: Vec<String>,
    pub routed: Vec<String>,
    pub default_route: bool,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

fn text(c: &iyakki_hotspot::subnet::Cidr) -> String {
    format!("{}/{}", c.addr, c.prefix)
}

impl From<&IfaceInfo> for IfaceWire {
    fn from(i: &IfaceInfo) -> IfaceWire {
        IfaceWire { name: i.name.clone(), kind: i.kind, carrier: i.carrier, up: i.up, cidrs: i.cidrs.iter().map(text).collect(), routed: i.routed.iter().map(text).collect(), default_route: i.default_route, rx_bytes: i.rx_bytes, tx_bytes: i.tx_bytes }
    }
}

impl From<IfaceWire> for IfaceInfo {
    /// An address that does not parse is dropped, never invented.
    fn from(w: IfaceWire) -> IfaceInfo {
        let list = |v: &[String]| v.iter().filter_map(|s| iyakki_hotspot::subnet::Cidr::parse(s)).collect::<Vec<_>>();
        IfaceInfo { cidrs: list(&w.cidrs), routed: list(&w.routed), name: w.name, kind: w.kind, carrier: w.carrier, up: w.up, default_route: w.default_route, rx_bytes: w.rx_bytes, tx_bytes: w.tx_bytes }
    }
}

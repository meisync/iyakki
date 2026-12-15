//! The firewall rule of a fleet (KI-5991): incoming TCP on the fleet port from the local networks, so the members of a fleet can
//! reach this computer when the firewall blocks incoming connections. It exists only while this computer is in a fleet (or waits
//! to join one) and its channel listens; it is listed in the firewall with the reason [`REASON_FLEET`] and can be removed like any
//! rule. Public addresses are never allowed by it. Same shape as [`crate::webrule`].

use crate::engine::{Engine, Status};
use crate::model::Config;
use crate::service::Handle;

pub const REASON_FLEET: &str = "fleet channel (removed when the fleet is left or closed)";

pub fn is_fleet(r: &crate::model::Rule) -> bool {
    r.comment == REASON_FLEET
}

/// The rule list with the fleet rules as wanted (`port`: the listening port, `None`: off) and what changed, as `(audit action, detail)`.
pub fn plan(cfg: &Config, port: Option<u16>, ipv6: bool) -> (Config, Vec<(String, String)>) {
    crate::webrule::plan_with(cfg, port, ipv6, REASON_FLEET, "fleet.firewall")
}

pub fn present(e: &Engine) -> bool {
    e.config().rules.iter().any(|r| is_fleet(r) && r.enabled)
}

/// Apply [`plan`] to the engine without the 60-second question (one TCP port, private networks only: it cannot cut anybody off; the
/// person approved the fleet change that wants it). Nothing is done while the person has a change waiting for Keep.
pub fn sync(h: &Handle, port: Option<u16>, who: &str) -> Result<Vec<(String, String)>, String> {
    let mut e = h.lock();
    if matches!(e.status(), Status::Pending { .. }) {
        return Ok(vec![]);
    }
    let (new, changes) = plan(e.config(), port, e.ctx().ipv6);
    if new == *e.config() {
        return Ok(vec![]);
    }
    e.propose(new, who)?;
    let _ = e.keep(who);
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Proto, Rule};

    #[test]
    fn ki5991_the_rule_exists_only_while_wanted_follows_the_port_never_opens_the_internet_and_leaves_other_rules_alone() {
        let mut cfg = Config::default();
        let mut mine = Rule::new(Kind::Ip, "192.168.1.5");
        mine.comment = "mine".into();
        cfg.add(mine);
        let mut web = Rule::new(Kind::Cidr, "10.0.0.0/8");
        web.comment = crate::webrule::REASON_WEB.into();
        web.proto = Proto::Tcp;
        web.ports = "8443".into();
        cfg.add(web);
        let (on, ch) = plan(&cfg, Some(7671), false);
        let rules: Vec<&Rule> = on.rules.iter().filter(|r| is_fleet(r)).collect();
        assert_eq!(rules.len(), 4, "10/8, 172.16/12, 192.168/16, 169.254/16");
        assert!(rules.iter().all(|r| r.proto == Proto::Tcp && r.ports == "7671" && r.kind == Kind::Cidr && r.expires == 0));
        assert!(!rules.iter().any(|r| r.value == "0.0.0.0/0" || r.value.contains("::")), "never a public address");
        assert!(ch.len() == 4 && ch.iter().all(|c| c.0 == "fleet.firewall.allow" && !c.1.to_lowercase().contains("key")), "{ch:?}");
        assert!(plan(&on, Some(7671), false).1.is_empty(), "steady");
        let (moved, ch) = plan(&on, Some(7700), false);
        assert!(moved.rules.iter().filter(|r| is_fleet(r)).all(|r| r.ports == "7700") && ch.iter().filter(|c| c.0 == "fleet.firewall.removed").count() == 4);
        let (off, ch) = plan(&on, None, false);
        assert!(!off.rules.iter().any(is_fleet) && off.rules.iter().any(|r| r.comment == "mine") && off.rules.iter().any(crate::webrule::is_web), "other rules stay");
        assert!(ch.len() == 4 && ch.iter().all(|c| c.0 == "fleet.firewall.removed"));
    }
}

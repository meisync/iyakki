//! A press at the screen reaches the core's card (KI-5958, KI-5920).
//!
//! The fleet and Machines pages ask their hard cards (`fleet.manage`, `fleet.join`, `fleet.assign`, `fleet.receive`) at the core, over the
//! core's own gate: the UI's gate never runs (D-SPLIT-03-ENV). The core has no screen of its own to ask, so before this every one of those cards
//! was refused with `no_card`, even for the person's own press at the machine. Now the UI program adds one trailing argument to those calls when
//! it makes them inside a press: `{"press": null}` for the person's own press, `{"press": "name"}` for a key or tap the paired computer `name` sent.
//! The core takes the argument off, believes it only from a connection that came over the machine's own UI socket (read from the transport,
//! never from the program), and runs the call inside its own card dispatch: a person's press answers the card, a paired computer's press is
//! answered by the trust level the core reads for that name (the never-list holds), and every answer is audited by the card's lookup.
//! A call made outside a press carries nothing and is refused as before.

use std::sync::Arc;

use iyakki_core_api::guarded::GestureCard;
use serde_json::{json, Value};

/// The calls that ask a hard card at the core: the trait, the method and how many arguments travel without the press.
pub(crate) const PRESSED: &[(&str, &str, usize)] = &[("ServicesHandle", "fleet_act", 1), ("ServicesHandle", "machines_act", 1)];

fn wire_args(iface: &str, method: &str) -> Option<usize> {
    PRESSED.iter().find(|(i, m, _)| *i == iface && *m == method).map(|x| x.2)
}

/// UI side: add the press of this thread to the arguments of a call that asks a hard card at the core.
pub(crate) fn attach(iface: &str, method: &str, mut args: Value) -> Value {
    if wire_args(iface, method).is_none() {
        return args;
    }
    if let (Some(by), Some(list)) = (iyakki_core_api::guarded::press_in_dispatch(), args.as_array_mut()) {
        list.push(json!({ "press": by }));
    }
    args
}

/// Core side: take the press off the arguments. `None`: no press was sent. `Some(by)`: the press, whether or not it may be believed (the caller
/// decides by the transport); the argument is always removed so the call has its own shape.
pub(crate) fn take(iface: &str, method: &str, args: &mut Value) -> Option<Option<String>> {
    let n = wire_args(iface, method)?;
    let list = args.as_array_mut().filter(|l| l.len() == n + 1)?;
    let last = list.last()?.as_object().filter(|o| o.len() == 1)?.get("press")?.clone();
    let by = match &last {
        Value::Null => None,
        // a name with a control character reads as no name: it then answers nothing
        Value::String(s) if !s.chars().any(char::is_control) && !s.is_empty() => Some(s.clone()),
        _ => return None,
    };
    list.pop();
    Some(by)
}

/// Run `serve` inside the card's dispatch for the press (or outside any, when the press is not to be believed or no card is set).
pub(crate) fn run<R>(card: Option<Arc<GestureCard>>, believed: Option<Option<String>>, serve: impl FnOnce() -> R) -> R {
    match (card, believed) {
        (Some(c), Some(None)) => c.dispatch(serve),
        (Some(c), Some(Some(by))) => c.dispatch_trusted(&by, serve),
        _ => serve(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_rides_as_one_trailing_argument_and_comes_off_again() {
        let gc = GestureCard::new(std::time::Duration::from_secs(1));
        let plain = attach("ServicesHandle", "fleet_act", json!([{"Tls": true}]));
        assert_eq!(plain, json!([{"Tls": true}]), "no press, nothing added");
        let mut mine = gc.dispatch(|| attach("ServicesHandle", "fleet_act", json!([{"Tls": true}])));
        assert_eq!(mine, json!([{"Tls": true}, {"press": null}]));
        assert_eq!(take("ServicesHandle", "fleet_act", &mut mine), Some(None));
        assert_eq!(mine, json!([{"Tls": true}]));
        let mut theirs = gc.dispatch_trusted("laptop", || attach("ServicesHandle", "machines_act", json!([1])));
        assert_eq!(take("ServicesHandle", "machines_act", &mut theirs), Some(Some("laptop".to_string())));
    }

    #[test]
    fn other_calls_carry_nothing_and_a_wrong_shape_is_left_alone() {
        let gc = GestureCard::new(std::time::Duration::from_secs(1));
        assert_eq!(gc.dispatch(|| attach("ServicesHandle", "on_login", json!(["a", "b"]))), json!(["a", "b"]));
        let mut other = json!([{"press": null}]);
        assert_eq!(take("ServicesHandle", "on_login", &mut other), None);
        for odd in [json!([1, 2, 3]), json!([1, {"press": 5}]), json!([1, {"press": "a", "x": 1}]), json!([1, "press"]), json!({})] {
            let mut a = odd.clone();
            assert_eq!(take("ServicesHandle", "fleet_act", &mut a), None, "{odd}");
            assert_eq!(a, odd, "untouched");
        }
        let mut ctl = json!([1, {"press": "a\nb"}]);
        assert_eq!(take("ServicesHandle", "fleet_act", &mut ctl), None, "a name with a control character is no press");
    }
}

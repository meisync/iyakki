//! Radio play over the UI socket (KI-1100). `play` and `play_in` take closures, so the generated proxy had stubbed them ("this call is not served over
//! the UI socket"): the play button of the UI program reached nobody. The screen sends the station and the list it may move on to; the CORE decides the
//! rest for the account signed in on the connection: which hosts may be reached (the account's policy), the player command (the person's voice
//! settings), and which approved certificates count (only a pin that is in the person's own saved list; a pin the screen made up is dropped).

#![allow(non_snake_case)]

use std::sync::Arc;

use iyakki_agent_api::RadioApi;
use iyakki_tile_api::radio::{Around, Station};
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Lost, Registry, RemoteRadioApi};

/// The most stations a screen may hand over as the list to move on to.
const MAX_LIST: usize = 2000;

/// A station as the core accepts it from the screen: its approved certificate stays only when the person's saved list has this very pin for this address.
fn checked(mut s: Station, mine: &[Station]) -> Station {
    if s.cert_pin.is_some() && !mine.iter().any(|m| m.url == s.url && m.cert_pin == s.cert_pin) {
        s.cert_pin = None;
    }
    s
}

pub(crate) fn s_RadioApi_play_in(t: &Arc<dyn RadioApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))?;
    let (station, list): (Station, Vec<Station>) = de(a)?;
    if list.len() > MAX_LIST {
        return Err("that station list is too long".into());
    }
    let policy = reg.policy_of(&me)?;
    let side = reg.side();
    let (play_cmd, mine) = match &side.radio_person {
        Some(f) => f(&me),
        None => (String::new(), Vec::new()),
    };
    let station = checked(station, &mine);
    let list = list.into_iter().map(|s| checked(s, &mine)).collect();
    let audit = side.audit.clone().map(|f| {
        let who = me.clone();
        Arc::new(move |action: &str, subject: &str| f(action, &format!("{who} via the UI program: {subject}"))) as Arc<dyn Fn(&str, &str) + Send + Sync>
    });
    t.play_in(&station, Arc::new(move |h| policy.allows_host(h)), &play_cmd, Around { list, audit });
    // a real value: an answer with a null result reads as no answer at all
    ser(&true)
}

pub(crate) fn s_RadioApi_play(t: &Arc<dyn RadioApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    s_RadioApi_play_in(t, reg, a)
}

pub(crate) fn c_RadioApi_play_in(s: &RemoteRadioApi, station: &Station, _allow: Arc<dyn Fn(&str) -> bool + Send + Sync>, _play_cmd: &str, around: Around) {
    if let Err(e) = s.rpc.call::<bool>("RadioApi", s.obj, "play_in", json!([station, around.list])) {
        <() as Lost>::lost(&e)
    }
}

pub(crate) fn c_RadioApi_play(s: &RemoteRadioApi, station: &Station, allow: Arc<dyn Fn(&str) -> bool + Send + Sync>, play_cmd: &str) {
    c_RadioApi_play_in(s, station, allow, play_cmd, Around::default())
}

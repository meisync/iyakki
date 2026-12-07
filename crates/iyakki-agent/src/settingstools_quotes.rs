//! Chat tools for Settings -> Desktop widgets (Q-HARI-WIDGETS): `desktop_widgets_status` (free) and `desktop_widgets_set` (asks every time:
//! the widget board on or off, the stock bar on or off, the watch list).
//!
//! The assistant can NEVER give the person's yes to the consent card (it is answered on the Settings page) and can never type the Finnhub
//! key: `vault_request` with the name `finnhub-key` opens the masked form the person types into. Turning the stock bar on without the yes is
//! refused in the same words the page uses.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::settingstools::{no_args, Entry, Env};
use iyakki_shared::quotes as q;

const TAB: &str = "Appearance";
pub const TOOLS: [&str; 2] = ["desktop_widgets_status", "desktop_widgets_set"];

pub const PROMPT_RULE: &str = "\nDESKTOP WIDGETS (Settings -> Desktop widgets, off by default): desktop_widgets_status says whether the widget board (clock, calendar, today; nothing leaves the computer) and the stock bar are on, the watch list, whether the person said yes to sending the symbols to Finnhub and whether their Finnhub key is stored (never the key). desktop_widgets_set (widgets, stock_bar, symbols, add_symbols, remove_symbols) asks the person every time; to add one symbol use add_symbols (symbols replaces the whole list). Say to the person only what the Done sentence says: it reads the setting back and says whether the stock bar really shows the list (it may be off, or lack the yes or the key). PayPal is PYPL. You cannot give the yes (the person answers the consent card on the Settings page) and you cannot type the key: ask for it with vault_request, name finnhub-key. Quotes can be late or wrong; never present them as advice.";

fn status(e: &Env, key_stored: bool) -> String {
    let p = q::person(&e.dir, &e.user);
    format!(
        "Widget board: {}. Stock bar: {}. Watch list: {}. Your yes to sending the symbols to Finnhub: {}. Finnhub key in your vault: {}. {}",
        if p.widgets { "on" } else { "off" },
        if p.stock_bar { "on" } else { "off" },
        p.symbols.join(", "),
        p.consent.as_deref().map_or("not given".to_string(), |d| format!("given on {d}")),
        if key_stored { "stored" } else { "not stored" },
        if !key_stored { q::NEEDS_KEY } else { "" },
    ) + &format!(" {}", shown_line(&p, key_stored))
}

/// What the home screen really shows of the watch list now, in words (owner bug 2026-12-04: "added PYPL" while nothing was on the widget). The list
/// being saved is not the same as it being shown: the bar must be on, the person's yes given and the key stored, and the panel lists as many symbols
/// from the top as fit its height (the rest is counted as `+N more`).
fn shown_line(p: &q::Person, key_stored: bool) -> String {
    if !p.stock_bar {
        "The stock bar is off, so nothing of the watch list is shown on the home screen yet (turn the stock bar on).".to_string()
    } else if p.consent.is_none() {
        format!("The stock bar is on but nothing is shown: {}.", q::NEEDS_CONSENT)
    } else if !key_stored {
        format!("The stock bar is on but nothing is shown: {}.", q::NEEDS_KEY)
    } else {
        "The stock panel lists the symbols from the top of the watch list as many as fit its height and counts the rest as \"+N more\"; a symbol Finnhub does not know shows a dash.".to_string()
    }
}

struct Change {
    widgets: Option<bool>,
    stock_bar: Option<bool>,
    symbols: Option<Vec<String>>,
    /// Symbols to put at the end of the watch list (the list as it is now, plus these).
    add: Vec<String>,
    /// Symbols to take off the watch list.
    remove: Vec<String>,
}

fn words(a: &Value, k: &str) -> Result<Vec<String>, String> {
    match a.get(k) {
        None => Ok(Vec::new()),
        Some(v) => v.as_array().ok_or(format!("`{k}` must be a list of stock symbols"))?.iter().map(|s| s.as_str().map(str::to_string).ok_or(format!("each symbol in `{k}` must be text"))).collect(),
    }
}

fn parse(a: &Value) -> Result<Change, String> {
    let b = |k: &str| a.get(k).map(|v| v.as_bool().ok_or_else(|| format!("`{k}` must be true or false"))).transpose();
    let symbols = a
        .get("symbols")
        .map(|v| v.as_array().ok_or("`symbols` must be a list of stock symbols".to_string()).and_then(|l| l.iter().map(|s| s.as_str().map(str::to_string).ok_or("each symbol must be text".to_string())).collect::<Result<Vec<_>, _>>()))
        .transpose()?;
    let c = Change { widgets: b("widgets")?, stock_bar: b("stock_bar")?, symbols, add: words(a, "add_symbols")?, remove: words(a, "remove_symbols")? };
    if c.widgets.is_none() && c.stock_bar.is_none() && c.symbols.is_none() && c.add.is_empty() && c.remove.is_empty() {
        return Err("give at least one of `widgets`, `stock_bar`, `symbols`, `add_symbols`, `remove_symbols`".into());
    }
    if c.symbols.is_some() && (!c.add.is_empty() || !c.remove.is_empty()) {
        return Err("give `symbols` (the whole list) or `add_symbols` / `remove_symbols`, not both".into());
    }
    Ok(c)
}

fn describe(c: &Change) -> String {
    let mut p = Vec::new();
    match c.widgets {
        Some(true) => p.push("show the desktop widget board (clock, calendar, today) on the home screen".to_string()),
        Some(false) => p.push("hide the desktop widget board".to_string()),
        None => {}
    }
    match c.stock_bar {
        Some(true) => p.push("show the stock bar: the symbols of your watch list are sent to Finnhub (finnhub.io) with your own key".to_string()),
        Some(false) => p.push("hide the stock bar (nothing is sent to Finnhub any more)".to_string()),
        None => {}
    }
    if let Some(s) = &c.symbols {
        p.push(format!("set the watch list to {}", s.join(", ")));
    }
    if !c.add.is_empty() {
        p.push(format!("add {} to the watch list", c.add.join(", ")));
    }
    if !c.remove.is_empty() {
        p.push(format!("take {} off the watch list", c.remove.join(", ")));
    }
    p.join(", ")
}

/// The watch list a change leads to (`None`: the list is not touched). `symbols` replaces; `add_symbols` and `remove_symbols` work on the list as it is.
/// A typed symbol that cleaning changed (`pypl!` -> `PYPL`) is said in `notes`; one that is nothing is refused in words; a list of more than
/// [`q::MAX_SYMBOLS`] is refused in words (never cut).
fn list_after(c: &Change, now: &[String], notes: &mut Vec<String>) -> Result<Option<Vec<String>>, String> {
    let clean = |t: &str, notes: &mut Vec<String>| -> Result<String, String> {
        let s = q::clean_symbol(t).ok_or_else(|| format!("`{t}` is not a stock symbol (letters and digits, up to 15)"))?;
        if s != t.trim().to_uppercase() {
            notes.push(format!("`{t}` was kept as {s}."));
        }
        Ok(s)
    };
    if let Some(list) = &c.symbols {
        let mut v = Vec::new();
        for t in list {
            let s = clean(t, notes)?;
            if !v.contains(&s) {
                v.push(s);
            }
        }
        return Ok(Some(v));
    }
    if c.add.is_empty() && c.remove.is_empty() {
        return Ok(None);
    }
    let mut v: Vec<String> = now.to_vec();
    for t in &c.remove {
        let s = clean(t, notes)?;
        if !v.contains(&s) {
            return Err(format!("{s} is not on the watch list ({}), so it cannot be taken off.", v.join(", ")));
        }
        v.retain(|x| *x != s);
    }
    for t in &c.add {
        let s = clean(t, notes)?;
        if v.contains(&s) {
            notes.push(format!("{s} was already on the watch list."));
        } else {
            v.push(s);
        }
    }
    if v.len() > q::MAX_SYMBOLS {
        return Err(format!("The watch list holds at most {} symbols and this would make {}: take one off first (remove_symbols). It is now {}.", q::MAX_SYMBOLS, v.len(), now.join(", ")));
    }
    Ok(Some(v))
}

/// `key_present` says whether the key is stored (never its value).
pub fn entries(env: &Env, key_present: Arc<dyn Fn() -> bool + Send + Sync>) -> Vec<Entry> {
    let mut v = Vec::new();
    let (kp1, kp2) = (key_present.clone(), key_present);
    {
        let e = env.clone();
        v.push(Entry::read(TAB, "desktop_widgets_status", "Show whether the desktop widget board and the stock bar are on, the watch list, whether you said yes to sending the symbols to Finnhub and whether your Finnhub key is stored. Never shows the key.", no_args(), move |_| Ok(status(&e, kp1()))));
    }
    {
        let e = env.clone();
        let schema = json!({"type": "object", "properties": {
            "widgets": {"type": "boolean", "description": "Show the widget board (clock, calendar, today) on the home screen. Nothing leaves the computer."},
            "stock_bar": {"type": "boolean", "description": "Show the stock bar. Refused until the person said yes on the Settings page. Sends the watch list's symbols to Finnhub."},
            "symbols": {"type": "array", "items": {"type": "string"}, "description": "The WHOLE watch list, 1 to 10 symbols; it replaces the list that is there. To add one symbol use add_symbols."},
            "add_symbols": {"type": "array", "items": {"type": "string"}, "description": "Symbols to add at the end of the watch list (the others stay). Example: [\"PYPL\"] for PayPal."},
            "remove_symbols": {"type": "array", "items": {"type": "string"}, "description": "Symbols to take off the watch list."}}});
        v.push(
            Entry::change(TAB, "desktop_widgets_set", "Change the desktop widgets: the board on or off, the stock bar on or off, the watch list. The person approves a card every time; the yes to Finnhub and the key are never set by this tool.", schema, |a| match parse(a) {
                Ok(c) => describe(&c),
                Err(x) => format!("desktop_widgets_set (invalid: {x})"),
            }, move |a| {
                let c = parse(a)?;
                let mut notes: Vec<String> = Vec::new();
                let target = list_after(&c, &q::person(&e.dir, &e.user).symbols, &mut notes)?;
                if let Some(list) = &target {
                    q::set_symbols(&e.dir, &e.user, list)?;
                }
                if let Some(on) = c.widgets {
                    q::set_widgets(&e.dir, &e.user, on)?;
                }
                if let Some(on) = c.stock_bar {
                    q::set_stock_bar(&e.dir, &e.user, on)?;
                }
                // read it back: what is said below is what the file holds now, never what was asked
                let now = q::person(&e.dir, &e.user);
                if let Some(list) = &target {
                    if now.symbols != *list {
                        return Err(format!("The watch list was not kept: it should be {} but this computer holds {}. Nothing more was changed.", list.join(", "), now.symbols.join(", ")));
                    }
                }
                if c.widgets.is_some_and(|on| now.widgets != on) || c.stock_bar.is_some_and(|on| now.stock_bar != on) {
                    return Err("A switch was not kept: this computer holds a different state than the one asked for.".into());
                }
                e.audit("settings.desktop_widgets", &describe(&c));
                let mut out = String::from("Done.");
                for n in &notes {
                    out.push(' ');
                    out.push_str(n);
                }
                for s in c.add.iter().filter_map(|s| q::clean_symbol(s)) {
                    if let Some(i) = now.symbols.iter().position(|x| *x == s) {
                        out.push_str(&format!(" {s} is on the watch list (place {} of {}).", i + 1, now.symbols.len()));
                    }
                }
                Ok(format!("{out} {}", status(&e, kp2())))
            })
            .with_refusal(|a| parse(a).err()),
        );
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Tools;
    use crate::settingstools_tests::{assert_policy, rig, tools};

    #[test]
    fn status_is_free_set_asks_and_there_is_no_way_to_consent_or_type_the_key() {
        let r = rig("widgets", false);
        let t = tools(&r, entries(&r.env, Arc::new(|| false)));
        assert_policy(&t, &["desktop_widgets_status"], &["desktop_widgets_set"]);
        for d in t.defs() {
            let text = format!("{} {}", d.spec.name, d.spec.schema);
            assert!(!text.contains("api_key") && !text.contains("\"key\"") && !text.contains("consent\""), "no argument carries the key or the yes: {text}");
        }
        let s = t.call("desktop_widgets_status", &json!({})).unwrap();
        assert!(s.contains("Widget board: off") && s.contains("Stock bar: off") && s.contains("not given") && s.contains("not stored") && s.contains("Add your Finnhub key in Settings to see quotes"), "{s}");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn the_stock_bar_needs_the_persons_yes_which_no_tool_gives() {
        let r = rig("widgets-set", false);
        let t = tools(&r, entries(&r.env, Arc::new(|| true)));
        assert!(t.refusal("desktop_widgets_set", &json!({})).is_some());
        assert!(t.refusal("desktop_widgets_set", &json!({"stock_bar": "yes"})).is_some());
        let e = t.call("desktop_widgets_set", &json!({"stock_bar": true})).unwrap_err();
        assert!(e.contains("Say yes in Settings"), "{e}");
        assert!(!q::person(&r.dir, "ada").stock_bar);
        // the board needs no yes: nothing leaves the computer
        assert!(t.call("desktop_widgets_set", &json!({"widgets": true})).unwrap().contains("Widget board: on"));
        // the person says yes on the page
        q::grant(&r.dir, "ada", "2026-12-03").unwrap();
        let out = t.call("desktop_widgets_set", &json!({"stock_bar": true, "symbols": ["aapl", "msft"]})).unwrap();
        assert!(out.contains("Stock bar: on") && out.contains("AAPL, MSFT") && out.contains("stored"), "{out}");
        assert!(t.call("desktop_widgets_set", &json!({"symbols": []})).is_err());
        assert!(r.audits.lock().unwrap().iter().any(|l| l.contains("settings.desktop_widgets") && l.contains("Finnhub")));
        assert!(!r.audits.lock().unwrap().iter().any(|l| l.contains("finnhub-key")));
        let p = t.preview("desktop_widgets_set", &json!({"stock_bar": true}));
        let _ = p;
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    // ---- owner bug 2026-12-04: "add PYPL to the stock widget" was answered with a yes and nothing was on the widget ----

    fn bar_ready(r: &crate::settingstools_tests::Rig) {
        q::grant(&r.dir, "ada", "2026-12-04").unwrap();
        q::set_stock_bar(&r.dir, "ada", true).unwrap();
    }

    #[test]
    fn add_symbols_puts_pypl_at_the_end_and_says_where_it_is() {
        let r = rig("widgets-add", false);
        let t = tools(&r, entries(&r.env, Arc::new(|| true)));
        bar_ready(&r);
        let out = t.call("desktop_widgets_set", &json!({"add_symbols": ["pypl"]})).unwrap();
        assert_eq!(q::person(&r.dir, "ada").symbols, ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "PYPL"]);
        assert!(out.contains("PYPL is on the watch list (place 6 of 6)"), "{out}");
        assert!(out.contains("as many as fit its height"), "{out}");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn done_says_the_bar_shows_nothing_while_it_is_off_or_lacks_the_yes_or_the_key() {
        let r = rig("widgets-off", false);
        let off = tools(&r, entries(&r.env, Arc::new(|| true)));
        let out = off.call("desktop_widgets_set", &json!({"add_symbols": ["PYPL"]})).unwrap();
        assert!(out.contains("The stock bar is off, so nothing of the watch list is shown"), "{out}");
        // on, yes given, but no key stored
        bar_ready(&r);
        let nokey = tools(&r, entries(&r.env, Arc::new(|| false)));
        let out = nokey.call("desktop_widgets_set", &json!({"add_symbols": ["MSTR"]})).unwrap();
        assert!(out.contains("nothing is shown") && out.contains("Finnhub key"), "{out}");
        assert!(nokey.call("desktop_widgets_status", &json!({})).unwrap().contains("nothing is shown"));
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_symbol_that_cleaning_changed_or_that_is_nothing_is_said_in_words_never_ok() {
        let r = rig("widgets-clean", false);
        let t = tools(&r, entries(&r.env, Arc::new(|| true)));
        let out = t.call("desktop_widgets_set", &json!({"add_symbols": ["pypl!"]})).unwrap();
        assert!(out.contains("`pypl!` was kept as PYPL"), "{out}");
        let e = t.call("desktop_widgets_set", &json!({"add_symbols": ["???"]})).unwrap_err();
        assert!(e.contains("`???` is not a stock symbol"), "{e}");
        assert!(!q::person(&r.dir, "ada").symbols.contains(&"???".to_string()));
        let e = t.call("desktop_widgets_set", &json!({"remove_symbols": ["TSLA"]})).unwrap_err();
        assert!(e.contains("TSLA is not on the watch list"), "{e}");
        let out = t.call("desktop_widgets_set", &json!({"add_symbols": ["aapl"]})).unwrap();
        assert!(out.contains("AAPL was already on the watch list"), "{out}");
        let _ = std::fs::remove_dir_all(&r.dir);
    }

    #[test]
    fn a_full_watch_list_refuses_one_more_in_words_and_stays_as_it_was() {
        let r = rig("widgets-full", false);
        let t = tools(&r, entries(&r.env, Arc::new(|| true)));
        let ten: Vec<String> = (0..10).map(|i| format!("S{i}")).collect();
        t.call("desktop_widgets_set", &json!({"symbols": ten})).unwrap();
        let e = t.call("desktop_widgets_set", &json!({"add_symbols": ["PYPL"]})).unwrap_err();
        assert!(e.contains("holds at most 10") && e.contains("remove_symbols"), "{e}");
        assert_eq!(q::person(&r.dir, "ada").symbols.len(), 10);
        let out = t.call("desktop_widgets_set", &json!({"remove_symbols": ["S9"], "widgets": true})).unwrap();
        assert!(out.contains("S0") && !q::person(&r.dir, "ada").symbols.contains(&"S9".to_string()), "{out}");
        // the whole list and the pieces are two ways: not both
        assert!(t.refusal("desktop_widgets_set", &json!({"symbols": ["A"], "add_symbols": ["B"]})).is_some());
        assert!(t.refusal("desktop_widgets_set", &json!({"add_symbols": "PYPL"})).is_some());
        let _ = std::fs::remove_dir_all(&r.dir);
    }
}

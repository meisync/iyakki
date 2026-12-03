//! The languages and stations of Radio as the nodes of an SDK `TreeView` (F-SDK-5702, slice 1). Pure: it reads nothing and draws nothing; the app builds the
//! nodes from what the port gave it, keeps a `TreeView` in step and answers the tests through `RadioApp::tree_*`. Drawing the tree in the languages' pane, its
//! keys, wheel and touch, and the goldens are the next row (F-SDK-8701); until then the languages' list is what is on the screen.
//!
//! The ids: `my` (My stations), `lang/<i>` (the language at index `i`), `found` (the search results); a station under a branch is `<branch id>/<j>`.
//! To remove: delete this file, its `mod` line and the `tree` field and `tree_*` methods of `RadioApp`.

use iyakki_ui_sdk::radio::{Lang, Station};
use iyakki_ui_sdk::treeview::Node;

/// What a row of the tree is: the tab it belongs to and, for a station, its index in that tab's list. `None` for an id that is not of this tree.
pub(crate) fn target(id: &str, base_tabs: usize) -> Option<(usize, Option<usize>)> {
    let mut parts = id.split('/');
    let tab = match parts.next()? {
        "my" => 0,
        "found" => base_tabs,
        "lang" => parts.next()?.parse::<usize>().ok()? + 1,
        _ => return None,
    };
    let station = match parts.next() {
        None => None,
        Some(j) => Some(j.parse::<usize>().ok()?),
    };
    if parts.next().is_some() {
        return None;
    }
    Some((tab, station))
}

fn leaves(branch: &str, stations: &[(String, String)], on_air: Option<&str>) -> Vec<Node> {
    stations
        .iter()
        .enumerate()
        .map(|(j, (name, _))| {
            let n = Node::leaf(&format!("{branch}/{j}"), name);
            if on_air == Some(name.as_str()) { n.with_detail("on air") } else { n }
        })
        .collect()
}

/// My stations, the languages and (while there is one) the search results, each with its stations below it and the number of them as its detail.
pub(crate) fn nodes(langs: &[Lang], mine: &[Station], found: Option<&[Station]>, on_air: Option<&str>) -> Vec<Node> {
    let pairs = |s: &[Station]| -> Vec<(String, String)> { s.iter().map(|x| (x.name.clone(), x.url.clone())).collect() };
    let mut out = Vec::new();
    let m = pairs(mine);
    out.push(Node { children: leaves("my", &m, on_air), ..Node::leaf("my", "My stations").with_detail(&m.len().to_string()).pinned() });
    for (i, l) in langs.iter().enumerate() {
        let id = format!("lang/{i}");
        out.push(Node { children: leaves(&id, &l.stations, on_air), ..Node::leaf(&id, &l.name).with_detail(&l.stations.len().to_string()) });
    }
    if let Some(f) = found {
        let f = pairs(f);
        out.push(Node { children: leaves("found", &f, on_air), ..Node::leaf("found", "Search results").with_detail(&f.len().to_string()).pinned() });
    }
    out
}

/// The id of the branch holding the station on air (the first that has it), so the app can open it.
pub(crate) fn branch_of_on_air(langs: &[Lang], mine: &[Station], on_air: &str) -> Option<String> {
    if mine.iter().any(|s| s.name == on_air) {
        return Some("my".into());
    }
    langs.iter().position(|l| l.stations.iter().any(|(n, _)| n == on_air)).map(|i| format!("lang/{i}"))
}

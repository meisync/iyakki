//! F-SDK-7484 (lane S3): the next pages of issues and pull requests, as each kind of host is asked for them. Pure text, no network.
//! How to remove: delete this file, its `mod` line at the end of `gitbrowse.rs`, `issues_tail` and `RepoReader::issues_page`.

use super::*;

#[test]
fn every_kind_of_host_is_asked_for_the_page_it_is_given_and_page_one_is_what_it_always_was() {
    for kind in [Kind::GitHub, Kind::GitLab, Kind::Gitea] {
        for pulls in [false, true] {
            let first = issues_tail(kind, pulls, 1);
            let second = issues_tail(kind, pulls, 2);
            let third = issues_tail(kind, pulls, 3);
            assert!(first.contains(&format!("{ISSUES}")), "{first}");
            assert!(second.contains("page=2") && third.contains("page=3"), "{kind:?}: {second} {third}");
            assert!(!first.contains("&page="), "page one has no page parameter, as before: {first}");
            assert_eq!(second.replace("page=2", ""), first.clone() + "&", "{kind:?} {pulls}: only the page differs: {second} vs {first}");
        }
    }
    // a page that is not a number a host would take is read as the first
    assert_eq!(issues_tail(Kind::GitHub, false, 0), issues_tail(Kind::GitHub, false, 1));
}

#[test]
fn the_pages_of_a_list_that_holds_pull_requests_among_the_issues_are_still_cut_to_the_page_size() {
    let v = serde_json::json!((0..ISSUES + 7).map(|i| serde_json::json!({ "number": i, "title": "t", "state": "open", "user": { "login": "x" } })).collect::<Vec<_>>());
    assert!(parse_issue_page(&v, Kind::Gitea, false).len() <= ISSUES);
}

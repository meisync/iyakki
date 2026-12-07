//! F-SDK-7484 (lane X2): the comments of an issue as the three kinds of host answer them. Pure parsing of the host's JSON, no network.
//! How to remove: delete this file, its `mod` line at the end of `gitbrowse.rs`, `parse_comments`, `CommentInfo` and `RepoReader::issue_comments`.

use super::*;
use serde_json::json;

#[test]
fn github_and_gitea_comments_are_read_oldest_first_with_the_login_as_author() {
    let v = json!([
        { "user": { "login": "amy" }, "created_at": "2026-11-02T10:00:00Z", "body": "Second." },
        { "user": { "login": "bob" }, "created_at": "2026-11-01T09:30:00Z", "body": "First.\nTwo lines." }
    ]);
    for kind in [Kind::GitHub, Kind::Gitea] {
        let c = parse_comments(&v, kind);
        assert_eq!(c.iter().map(|c| c.author.as_str()).collect::<Vec<_>>(), ["bob", "amy"], "{kind:?}: oldest first");
        assert_eq!(c[0].body, "First.\nTwo lines.");
        assert!(c[0].when > 1_700_000_000 && c[0].when < c[1].when);
    }
}

#[test]
fn gitlab_notes_the_system_wrote_are_not_comments_and_the_username_is_the_author() {
    let v = json!([
        { "author": { "username": "cy" }, "created_at": "2026-11-01T09:30:00Z", "body": "changed the label to bug", "system": true },
        { "author": { "username": "dee" }, "created_at": "2026-11-01T10:30:00Z", "body": "A real comment.", "system": false }
    ]);
    let c = parse_comments(&v, Kind::GitLab);
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].author.as_str(), c[0].body.as_str()), ("dee", "A real comment."));
}

#[test]
fn an_answer_that_is_not_a_list_has_no_comments_and_there_are_never_more_than_the_page_limit() {
    assert!(parse_comments(&json!({ "message": "Not Found" }), Kind::GitHub).is_empty());
    let many: Vec<serde_json::Value> = (0..ISSUES + 20).map(|i| json!({ "user": { "login": "x" }, "created_at": "2026-11-01T09:30:00Z", "body": format!("c{i}") })).collect();
    assert_eq!(parse_comments(&serde_json::Value::Array(many), Kind::GitHub).len(), ISSUES);
}

//! The computer's side of a port call from a phone. The order is the rule: read the call, find it in the list of calls that exist for a
//! phone, check the DEVICE's scope, and only then touch the real port (which makes the person's own role checks and approvals as it does
//! for the computer's own screen). Every call that is allowed or refused for its scope is audited by names only: the call and the run,
//! never a message's text, never a card's words.

use crate::scope::{needed, ScopeSet};
use crate::wire::{digest_body, fleet_role_body, waiting_body, agents_body, hits_body, prefs_body, prefs_read, spaces_body, subtasks_body, talk_body, templates_body, Answer, Call, CODE_BAD, CODE_REFUSED, CODE_SCOPE, CODE_UNAVAILABLE, CODE_UNKNOWN};
use iyakki_ui_sdk::agentinbox::AgentsPort;
use iyakki_ui_sdk::work::WorkError;

/// The longest message a phone may write to an agent.
pub const MAX_TELL: usize = 8 * 1024;
/// The longest words a phone may search the conversations for.
pub const MAX_SEARCH: usize = 200;

fn refusal(call: &Call, e: WorkError) -> Answer {
    match e {
        WorkError::Unavailable => Answer::no(call.id, &call.name, CODE_UNAVAILABLE, &e.words()),
        WorkError::Refused(w) => Answer::no(call.id, &call.name, CODE_REFUSED, &w),
    }
}

/// Answer one call line for a device that holds `scopes`. `audit(action, detail)` is told `mobile.call` or `mobile.call.refused` with the
/// call's name and the run's id.
pub fn serve_agents(port: &mut dyn AgentsPort, scopes: ScopeSet, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let call = match Call::parse(line) {
        Ok(c) => c,
        Err(e) => return Answer::no(0, "?", CODE_BAD, &e).text(),
    };
    if call.name == crate::scope::SCOPES_CALL {
        // what this device may do, so the phone can say no at once instead of after a round trip; nothing of the person's is in it
        return Answer::ok(&call, vec![scopes.text()]).text();
    }
    let Some(scope) = needed(&call.name) else {
        return Answer::no(call.id, &call.name, CODE_UNKNOWN, "This computer has no such call for a phone.").text();
    };
    // the first argument is the run, except for a search: the words searched for are never written down
    let run = call.args.first().filter(|_| call.name != "agents.search_talk").map(|a| a.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '@').take(64).collect::<String>()).unwrap_or_default();
    let named = |n: usize| if call.args.len() == n { Ok(()) } else { Err(Answer::no(call.id, &call.name, CODE_BAD, "The call has the wrong number of arguments.")) };
    if !scopes.has(scope) {
        audit("mobile.call.refused", &format!("{} {} lacks {}", call.name, run, scope.word()));
        return Answer::no(call.id, &call.name, CODE_SCOPE, scope.lacking()).text();
    }
    let said = |r: Result<String, WorkError>, call: &Call| match r {
        Ok(s) => Answer::ok(call, vec![crate::wire::esc(&s)]),
        Err(e) => refusal(call, e),
    };
    let answer = match call.name.as_str() {
        "agents.agents" => named(0).map(|_| port.agents().map(|l| Answer::ok(&call, agents_body(&l))).unwrap_or_else(|e| refusal(&call, e))),
        "mobile.waiting" => named(0).map(|_| match port.agents() {
            // the snoozes are the inbox's own keeping; a port that keeps none says so and nothing is snoozed
            Ok(l) => Answer::ok(&call, waiting_body(&l, &port.prefs().map(|p| p.snoozed).unwrap_or_default())),
            Err(e) => refusal(&call, e),
        }),
        "mobile.work_digest" => named(0).map(|_| port.background().map(|l| Answer::ok(&call, digest_body(&l))).unwrap_or_else(|e| refusal(&call, e))),
        "mobile.fleet_role" => named(0).map(|_| port.fleet_role().map(|w| Answer::ok(&call, fleet_role_body(&w))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.workspaces" => named(0).map(|_| port.workspaces().map(|v| Answer::ok(&call, spaces_body(&v))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.prefs" => named(0).map(|_| port.prefs().map(|p| Answer::ok(&call, prefs_body(&p))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.set_prefs" => named(3).map(|_| port.set_prefs(&prefs_read(&call.args)).map(|_| Answer::ok(&call, vec![])).unwrap_or_else(|e| refusal(&call, e))),
        "agents.talk" => named(1).map(|_| port.talk(&call.args[0]).map(|v| Answer::ok(&call, talk_body(&v))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.tell" => named(2).map(|_| if call.args[1].len() > MAX_TELL { Answer::no(call.id, &call.name, CODE_BAD, "That message is too long.") } else { said(port.tell(&call.args[0], &call.args[1]), &call) }),
        "agents.subtasks" => named(1).map(|_| port.subtasks(&call.args[0]).map(|v| Answer::ok(&call, subtasks_body(&v))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.search_talk" => named(1).map(|_| if call.args[0].len() > MAX_SEARCH { Answer::no(call.id, &call.name, CODE_BAD, "Those words are too long to search for.") } else { port.search_talk(&call.args[0]).map(|v| Answer::ok(&call, hits_body(&v))).unwrap_or_else(|e| refusal(&call, e)) }),
        "agents.templates" => named(0).map(|_| port.templates().map(|v| Answer::ok(&call, templates_body(&v))).unwrap_or_else(|e| refusal(&call, e))),
        "agents.tell_subtask" => named(3).map(|_| if call.args[2].len() > MAX_TELL { Answer::no(call.id, &call.name, CODE_BAD, "That message is too long.") } else { said(port.tell_subtask(&call.args[0], &call.args[1], &call.args[2]), &call) }),
        "agents.pause" => named(1).map(|_| said(port.pause(&call.args[0]), &call)),
        "agents.resume" => named(1).map(|_| said(port.resume(&call.args[0]), &call)),
        "agents.cancel" => named(1).map(|_| said(port.cancel(&call.args[0]), &call)),
        "agents.answer" => named(3).map(|_| match call.args[2].as_str() {
            "allow" => said(port.answer(&call.args[0], &call.args[1], true), &call),
            "deny" => said(port.answer(&call.args[0], &call.args[1], false), &call),
            _ => Answer::no(call.id, &call.name, CODE_BAD, "An approval is answered with allow or deny."),
        }),
        _ => Ok(Answer::no(call.id, &call.name, CODE_UNKNOWN, "This computer has no such call for a phone.")),
    };
    let answer = answer.unwrap_or_else(|bad| bad);
    // reads are not audited one by one (the inbox asks every few seconds); what changes something is, by names only
    if !matches!(scope, crate::scope::Scope::WorkRead) {
        audit("mobile.call", &format!("{} {} {}", call.name, run, if answer.result.is_ok() { "done" } else { "refused" }));
    }
    answer.text()
}

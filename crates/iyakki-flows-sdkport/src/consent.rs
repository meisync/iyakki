//! The assistant's browser questions (look, act, one step, hand-over, permission) between the agent's own request (`iyakki_shared::browserconsent`) and the plain mirror
//! the INBOX app and its wire use (`iyakki_ui_sdk::inbox`). The shell's dialog (`iyakki-apps`, `browser_consent.rs`) and the browser tile host (`iyakki-agent`,
//! `webservice/tileinbox.rs`, F-SDK-2802) convert the same way, because they share this one copy.

use iyakki_shared::browserconsent::{Answer, ConsentChoice, ConsentKind, ConsentRequest};
use iyakki_ui_sdk::inbox as api;

pub fn kind_to_api(k: ConsentKind) -> api::ConsentKind {
    match k {
        ConsentKind::Look => api::ConsentKind::Look,
        ConsentKind::Interact => api::ConsentKind::Interact,
        ConsentKind::Step => api::ConsentKind::Step,
        ConsentKind::Handover => api::ConsentKind::Handover,
        ConsentKind::Permission => api::ConsentKind::Permission,
    }
}

pub fn kind_from_api(k: api::ConsentKind) -> ConsentKind {
    match k {
        api::ConsentKind::Look => ConsentKind::Look,
        api::ConsentKind::Interact => ConsentKind::Interact,
        api::ConsentKind::Step => ConsentKind::Step,
        api::ConsentKind::Handover => ConsentKind::Handover,
        api::ConsentKind::Permission => ConsentKind::Permission,
    }
}

pub fn answer_to_api(a: Answer) -> api::Answer {
    match a {
        Answer::Allow => api::Answer::Allow,
        Answer::AllowSession => api::Answer::AllowSession,
        Answer::Deny => api::Answer::Deny,
        Answer::ApproveAll => api::Answer::ApproveAll,
        Answer::OneByOne => api::Answer::OneByOne,
        Answer::Continue => api::Answer::Continue,
        Answer::AllowOnce => api::Answer::AllowOnce,
        Answer::AlwaysAllow => api::Answer::AlwaysAllow,
        Answer::NotNow => api::Answer::NotNow,
        Answer::Block => api::Answer::Block,
    }
}

pub fn answer_from_api(a: api::Answer) -> Answer {
    match a {
        api::Answer::Allow => Answer::Allow,
        api::Answer::AllowSession => Answer::AllowSession,
        api::Answer::Deny => Answer::Deny,
        api::Answer::ApproveAll => Answer::ApproveAll,
        api::Answer::OneByOne => Answer::OneByOne,
        api::Answer::Continue => Answer::Continue,
        api::Answer::AllowOnce => Answer::AllowOnce,
        api::Answer::AlwaysAllow => Answer::AlwaysAllow,
        api::Answer::NotNow => Answer::NotNow,
        api::Answer::Block => Answer::Block,
    }
}

pub fn request_to_api(r: &ConsentRequest) -> api::ConsentRequest {
    api::ConsentRequest {
        id: r.id.clone(),
        user: r.user.clone(),
        kind: kind_to_api(r.kind),
        domain: r.domain.clone(),
        title: r.title.clone(),
        text: r.text.clone(),
        detail: r.detail.clone(),
        choices: r.choices.iter().map(|c| api::ConsentChoice { answer: answer_to_api(c.answer), label: c.label.clone() }).collect(),
        since: r.since,
        payload: r.payload.clone(),
        quiet: r.quiet,
    }
}

pub fn request_from_api(r: &api::ConsentRequest) -> ConsentRequest {
    ConsentRequest {
        id: r.id.clone(),
        user: r.user.clone(),
        kind: kind_from_api(r.kind),
        domain: r.domain.clone(),
        title: r.title.clone(),
        text: r.text.clone(),
        detail: r.detail.clone(),
        choices: r.choices.iter().map(|c| ConsentChoice { answer: answer_from_api(c.answer), label: c.label.clone() }).collect(),
        since: r.since,
        payload: r.payload.clone(),
        quiet: r.quiet,
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_and_answer_goes_across_and_back_as_itself_and_a_request_keeps_every_field() {
        for k in [ConsentKind::Look, ConsentKind::Interact, ConsentKind::Step, ConsentKind::Handover, ConsentKind::Permission] {
            assert_eq!(kind_from_api(kind_to_api(k)), k);
        }
        for a in [Answer::Allow, Answer::AllowSession, Answer::Deny, Answer::ApproveAll, Answer::OneByOne, Answer::Continue, Answer::AllowOnce, Answer::AlwaysAllow, Answer::NotNow, Answer::Block] {
            assert_eq!(answer_from_api(answer_to_api(a)), a);
        }
        let r = ConsentRequest { id: "c1".into(), user: "ann".into(), kind: ConsentKind::Interact, domain: "a.test".into(), title: "t".into(), text: "x".into(), detail: "d".into(), choices: vec![ConsentChoice { answer: Answer::OneByOne, label: "One by one".into() }], since: 7, payload: "p".into(), quiet: true };
        let back = request_from_api(&request_to_api(&r));
        assert_eq!((back.id.as_str(), back.user.as_str(), back.kind, back.domain.as_str(), back.since, back.quiet), ("c1", "ann", ConsentKind::Interact, "a.test", 7, true));
        assert_eq!((back.choices.len(), back.choices[0].answer, back.choices[0].label.as_str(), back.payload.as_str()), (1, Answer::OneByOne, "One by one", "p"));
    }
}

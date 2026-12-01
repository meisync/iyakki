//! Unit tests for the tile helpers: the sentence of a call that did not reach its answer, and the base64 reader of an event batch.

use super::*;

const SENTENCE: &str = "not served over the UI socket";

#[test]
fn an_unreached_call_keeps_the_socket_sentence_once() {
    assert_eq!(unreached("gone".to_string()), format!("{SENTENCE}: gone"));
    let already = format!("{SENTENCE}: gone");
    assert_eq!(unreached(already.clone()), already);
}

#[test]
fn an_event_batch_that_is_not_base64_is_refused() {
    match batch_in("!!") {
        Err(e) => assert_eq!(e, "the bytes are not valid base64"),
        Ok(_) => panic!("a text that is not base64 is refused"),
    }
}

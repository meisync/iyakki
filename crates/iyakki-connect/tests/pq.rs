// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! The connector offers the post-quantum hybrid (F-PQ-01): its client path (the tenant client of iyakki-link) against a fake tenant that also has the
//! hybrid ends on X25519MLKEM768, and the status counts it by the endpoint name only. A FAKE tenant: it proves the offer and the negotiation in
//! process, not a real peer.

mod common;

use iyakki_connect::{pins::Store, run, Ctx};
use std::io::Cursor;
use std::time::Duration;

#[test]
fn the_connector_ends_on_the_hybrid_with_a_tenant_that_has_it() {
    let r = common::start_remote();
    let d = std::env::temp_dir().join(format!("iyakki-connect-test-pq-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let c = Ctx { store: Store::new(&d), timeout: Duration::from_secs(5), interactive: false };
    let addr = &r.target.addr;
    let go = |input: &str, args: &[&str]| {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run(&a, &c, &mut Cursor::new(input.to_string()), &mut Vec::new())
    };
    go("", &["pin", addr, "--yes"]).unwrap();
    go("right\n", &["tenants", addr, common::USER]).unwrap();
    let st = iyakki_tlsprov::stat("link").expect("the client endpoint is recorded by its name");
    assert!(st.hybrid >= 1, "the connector's connection did not end on the hybrid: {st:?}");
    assert_eq!(st.last_group.as_deref(), Some("X25519MLKEM768"));
    let _ = std::fs::remove_dir_all(&d);
}

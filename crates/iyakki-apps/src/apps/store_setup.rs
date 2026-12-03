//! The Setup tab of the Store lives in the tile crate; this module re-exports it under the old path and holds the tests that need the real
//! services (the old tests of the Setup files run through the real port) or the agent fakes.

pub use iyakki_tile_store::store::setup::*;


#[cfg(test)]
#[allow(unused_imports)]
use crate::safeclamp::SafeClamp;
#[cfg(test)]
#[allow(unused_imports)]
use std::collections::HashSet;
#[cfg(test)]
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_tile_api::store_qi::Job;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_tile_store::setup_svc::K3s as Svc;
#[cfg(test)]
#[allow(unused_imports)]
use iyakki_tile_api::store_qi::{self as qi, Facts, Item, Presence};
#[cfg(test)]
#[allow(unused_imports)]
use super::{blink, Flow};
#[cfg(test)]
#[allow(unused_imports)]
use crate::apps::store_port::StorePort;
#[cfg(test)]
#[allow(unused_imports)]
use crate::fx;
#[cfg(test)]
#[allow(unused_imports)]
use crate::gfx::{rgb, Face, Gfx, Icon};
#[cfg(test)]
#[allow(unused_imports)]
use crate::scrolllist::ScrollList;
#[cfg(test)]
#[allow(unused_imports)]
use crate::ui::{Event, Key, TextField, DIM, ERR, MUTED, OK, R, TEXT};

#[cfg(test)]
#[path = "store_setup_fake_tests.rs"]
pub(crate) mod fake_tests;

#[cfg(test)]
#[path = "store_setup_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "store_setup_ai_tests.rs"]
mod ai_tests;

#[cfg(test)]
#[path = "store_setup_cluster_tests.rs"]
mod cluster_tests;

#[cfg(test)]
#[path = "store_setup_datasci_tests.rs"]
mod datasci_tests;
#[cfg(test)]
#[path = "store_setup_voice_tests.rs"]
mod voice_tests;

#[cfg(test)]
#[path = "store_setup_browserpkg_tests.rs"]
mod browserpkg_tests;
#[cfg(test)]
#[path = "store_setup_avbuild_tests.rs"]
mod avbuild_tests;

#[cfg(test)]
#[path = "store_setup_remove_tests.rs"]
mod remove_tests;

#[cfg(test)]
#[path = "store_setup_ollama_tests.rs"]
mod ollama_tests;


//! F-SDK-7490o (test first): the Models half of the model chooser's Manage models dialog over the Settings Models port. A model of the dialog is a provider of the
//! page (a key kept in the vault, or a local one); the port has no order and takes no key by vault name, and the adapter says so instead of pretending.

use crate::managedialog::ModelsManage;
use crate::ports::MemModels;
use iyakki_ui_sdk::modelmanage::{ManagePort, ModelKind};

fn adapter() -> (ModelsManage, MemModels) {
    let mem = MemModels::new(true);
    (ModelsManage::new(Box::new(mem.clone())), mem)
}

#[test]
fn the_providers_are_the_models_of_the_dialog_a_key_one_and_a_local_one() {
    let (mut a, _m) = adapter();
    let rows = a.models();
    let local = rows.iter().find(|r| r.id == "local-ollama").unwrap();
    let cloud = rows.iter().find(|r| r.id == "openai").unwrap();
    assert_eq!((local.kind, cloud.kind), (ModelKind::Local, ModelKind::Key));
    assert!(cloud.label.contains("OpenAI"), "{}", cloud.label);
}

#[test]
fn a_local_model_is_added_as_a_local_provider_and_a_provider_is_removed_through_the_port() {
    let (mut a, m) = adapter();
    assert!(a.add_local_model("phi-mini").is_ok());
    assert!(m.provider_ids().contains(&"phi-mini".to_string()));
    assert!(a.remove_model("phi-mini").is_ok());
    assert!(!m.provider_ids().contains(&"phi-mini".to_string()));
    assert!(a.add_local_model("1bad").is_err(), "the port's own rule for an id is kept");
}

#[test]
fn it_cannot_order_or_add_a_key_by_vault_name_and_says_so() {
    let (mut a, _m) = adapter();
    assert!(!a.can_order() && !a.can_add_key());
    assert!(a.move_model("openai", true).unwrap_err().contains("Settings, Models"));
    assert!(a.add_key_model("work-key", "gpt").unwrap_err().contains("Settings, Models"));
    assert!(a.agents().is_empty());
}

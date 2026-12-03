use super::*;

#[test]
fn test_target_id() {
    assert_eq!(Target::IyakkiTile.id(), "iyakki-tile");
    assert_eq!(Target::K3sService.id(), "k3s-service");
    assert_eq!(Target::McpServer.id(), "mcp-server");
    assert_eq!(Target::Skill.id(), "skill");
    assert_eq!(Target::WasmTool.id(), "wasm-tool");
    assert_eq!(Target::Library.id(), "library/other");
}

#[test]
fn test_target_label() {
    assert_eq!(Target::IyakkiTile.label(), "IYAKKI tile app");
    assert_eq!(Target::K3sService.label(), "Web service on k3s");
    assert_eq!(Target::McpServer.label(), "MCP server");
    assert_eq!(Target::Skill.label(), "Skill");
    assert_eq!(Target::WasmTool.label(), "WASM tool");
    assert_eq!(Target::Library.label(), "Library or other");
}

#[test]
fn test_target_from_id_valid() {
    assert_eq!(Target::from_id("iyakki-tile"), Some(Target::IyakkiTile));
    assert_eq!(Target::from_id("k3s-service"), Some(Target::K3sService));
    assert_eq!(Target::from_id("mcp-server"), Some(Target::McpServer));
    assert_eq!(Target::from_id("skill"), Some(Target::Skill));
    assert_eq!(Target::from_id("wasm-tool"), Some(Target::WasmTool));
    assert_eq!(Target::from_id("library/other"), Some(Target::Library));
}

#[test]
fn test_target_from_id_case_insensitive() {
    assert_eq!(Target::from_id("IYAKKI-TILE"), Some(Target::IyakkiTile));
    assert_eq!(Target::from_id("K3S-SERVICE"), Some(Target::K3sService));
    assert_eq!(Target::from_id("MCP-SERVER"), Some(Target::McpServer));
    assert_eq!(Target::from_id("SKILL"), Some(Target::Skill));
    assert_eq!(Target::from_id("WASM-TOOL"), Some(Target::WasmTool));
    assert_eq!(Target::from_id("LIBRARY/OTHER"), Some(Target::Library));
}

#[test]
fn test_target_from_id_label() {
    assert_eq!(Target::from_id("IYAKKI tile app"), Some(Target::IyakkiTile));
    assert_eq!(Target::from_id("Web service on k3s"), Some(Target::K3sService));
    assert_eq!(Target::from_id("MCP server"), Some(Target::McpServer));
    assert_eq!(Target::from_id("Skill"), Some(Target::Skill));
    assert_eq!(Target::from_id("WASM tool"), Some(Target::WasmTool));
    assert_eq!(Target::from_id("Library or other"), Some(Target::Library));
}

#[test]
fn test_target_from_id_invalid() {
    assert_eq!(Target::from_id(""), None);
    assert_eq!(Target::from_id("unknown"), None);
    assert_eq!(Target::from_id("iyakki_tile"), None);
}

#[test]
fn test_target_scaffold_kind() {
    assert_eq!(Target::IyakkiTile.scaffold_kind(), Some("tile"));
    assert_eq!(Target::McpServer.scaffold_kind(), Some("mcp-python"));
    assert_eq!(Target::Skill.scaffold_kind(), Some("skill"));
    assert_eq!(Target::WasmTool.scaffold_kind(), Some("wasm-tool"));
    assert_eq!(Target::K3sService.scaffold_kind(), None);
    assert_eq!(Target::Library.scaffold_kind(), None);
}

#[test]
fn test_target_deploys_to_k3s() {
    assert_eq!(Target::IyakkiTile.deploys_to_k3s(), false);
    assert_eq!(Target::K3sService.deploys_to_k3s(), true);
    assert_eq!(Target::McpServer.deploys_to_k3s(), false);
    assert_eq!(Target::Skill.deploys_to_k3s(), false);
    assert_eq!(Target::WasmTool.deploys_to_k3s(), false);
    assert_eq!(Target::Library.deploys_to_k3s(), false);
}

#[test]
fn test_target_is_package() {
    assert_eq!(Target::IyakkiTile.is_package(), true);
    assert_eq!(Target::K3sService.is_package(), false);
    assert_eq!(Target::McpServer.is_package(), true);
    assert_eq!(Target::Skill.is_package(), true);
    assert_eq!(Target::WasmTool.is_package(), true);
    assert_eq!(Target::Library.is_package(), false);
}

#[test]
fn test_target_all_order() {
    let expected = [
        Target::IyakkiTile,
        Target::K3sService,
        Target::McpServer,
        Target::Skill,
        Target::WasmTool,
        Target::Library,
    ];
    assert_eq!(Target::ALL, expected);
}

#[test]
fn test_target_eq() {
    assert_eq!(Target::IyakkiTile, Target::IyakkiTile);
    assert_eq!(Target::K3sService, Target::K3sService);
    assert_eq!(Target::McpServer, Target::McpServer);
    assert_eq!(Target::Skill, Target::Skill);
    assert_eq!(Target::WasmTool, Target::WasmTool);
    assert_eq!(Target::Library, Target::Library);
}

#[test]
fn test_target_ne() {
    assert_ne!(Target::IyakkiTile, Target::K3sService);
    assert_ne!(Target::McpServer, Target::Skill);
    assert_ne!(Target::WasmTool, Target::Library);
}

#[test]
fn test_target_clone() {
    let t1 = Target::IyakkiTile;
    let t2 = t1.clone();
    assert_eq!(t1, t2);
}

#[test]
fn test_target_copy() {
    let t1 = Target::IyakkiTile;
    let t2 = t1;
    assert_eq!(t1, t2);
}

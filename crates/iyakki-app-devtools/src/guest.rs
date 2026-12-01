//! The wasm32 build: the exports of tile ABI 1 over DEV TOOLS, with the dock behind the tile's one door (`call`). The thirteen tools are plain functions of the pure
//! engine, so they run inside the sandbox as they are. What needs the machine does not: reading `@/path` files, saving a QR picture, ping and the port checker
//! each answer a sentence that says so (never silence, never a pretend result), until the core serves those domains to the browser tile (F-SDK-2364). The clipboard is
//! the tile's own copy slot here.
use crate::DevToolsApp;
use iyakki_sdk_tile::ports::{CoreDock, Shared};
use iyakki_sdk_tile::{kit, SdkTile};
use iyakki_ui_sdk::devtools::{DevToolsPort, NetState};

const NEEDS_CORE: &str = "This needs the core's files and network, which the browser tile does not have yet.";

/// The port inside the sandbox: pure tools only.
#[derive(Default)]
struct SandboxTools {
    clip: Option<String>,
}

impl DevToolsPort for SandboxTools {
    fn read_text_file(&mut self, _path: &str, _max: u64) -> Result<String, String> {
        Err(NEEDS_CORE.into())
    }
    fn save_picture(&mut self, _name: &str, _bytes: &[u8]) -> Result<String, String> {
        Err(NEEDS_CORE.into())
    }
    fn png_with_dpi(&mut self, _w: u32, _h: u32, _rgba: &[u8], _dpi: f32) -> Result<Vec<u8>, String> {
        Err(NEEDS_CORE.into())
    }
    fn stamp(&mut self) -> String {
        // no clock in the sandbox: a picture cannot be saved here, so no file name is made from this
        String::new()
    }
    fn audit(&mut self, _action: &str, _detail: &str) {}
    fn net_ping(&mut self, _host: &str, _count: usize) -> Result<(), String> {
        Err(NEEDS_CORE.into())
    }
    fn net_ports(&mut self, _host: &str, _spec: &str) -> Result<(), String> {
        Err(NEEDS_CORE.into())
    }
    fn net_poll(&mut self) -> Option<NetState> {
        None
    }
    fn net_stop(&mut self) {}
    fn clipboard_paste(&mut self) -> Option<String> {
        self.clip.clone()
    }
    fn clipboard_copy(&mut self, text: &str) {
        self.clip = Some(text.to_string());
    }
}

fn make(src: kit::guest::HostSource) -> Box<dyn kit::App> {
    let door = Shared::new(src);
    Box::new(SdkTile::new(DevToolsApp::new(Box::new(SandboxTools::default())), Box::new(CoreDock::new(door))))
}

kit::export_tile!(make);

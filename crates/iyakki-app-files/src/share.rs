//! F-SDK-2466: the per-folder Share switch. Turning a folder or drive on for the network (SFTP, DLNA for media, FTPS, or plain FTP only when it
//! is read only on the local network) is a plan first: `ask_text` says what will be shared, with whom it is read only, and the address the others
//! connect to; `turn_on` starts the server only after the person said yes. The people connected come from the server, and a stop or an unplug
//! ends the share. Nothing here opens a port: the server is behind the [`ShareServer`] port (the core's; a made-up one in the tests).
//! Rules written where the plan was silent (the stricter choice): a path that climbs out of the folder (`..`, a leading `/`) is refused; DLNA
//! is always read only; plain FTP is refused unless read only on the local network; FTP is off by default.
//! HOW to remove: delete this file, `share_tests.rs` and the `pub mod share;` and `mod share_tests;` lines in `lib.rs`.

/// The protocols a folder can be shared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// The in-house SFTP server, scope-confined to the account.
    Sftp,
    /// DLNA/UPnP for media folders (read only).
    Dlna,
    /// FTP over TLS.
    Ftps,
    /// Plain FTP: sends passwords in the clear, so only read only on the local network.
    FtpPlain,
}

impl Protocol {
    /// The name a person sees.
    pub fn name(self) -> &'static str {
        match self {
            Protocol::Sftp => "SFTP",
            Protocol::Dlna => "DLNA (media)",
            Protocol::Ftps => "FTPS",
            Protocol::FtpPlain => "FTP",
        }
    }
}

/// One share switch of one folder or drive in the Files view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareSwitch {
    /// The place (`usb-1`, `my-files`) the folder is in.
    pub place: String,
    /// The folder, inside the place (plain, no `..`).
    pub path: String,
    pub protocol: Protocol,
    /// Shared now.
    pub on: bool,
    /// Asked for read only (DLNA is read only whatever this says).
    pub read_only: bool,
    /// The address is on the local network (plain FTP needs this).
    pub local_network: bool,
    /// The address the others connect to, once it is on.
    pub address: Option<String>,
}

impl ShareSwitch {
    /// A new switch: off, read write, not on the local network. Creating it starts nothing.
    pub fn new(place: &str, path: &str, protocol: Protocol) -> ShareSwitch {
        ShareSwitch { place: place.into(), path: path.into(), protocol, on: false, read_only: false, local_network: false, address: None }
    }

    /// Whether others can only read: DLNA always, the others as asked.
    pub fn effective_read_only(&self) -> bool {
        self.protocol == Protocol::Dlna || self.read_only
    }

    /// The people connected to this share (none while it is off).
    pub fn connected(&self, server: &dyn ShareServer) -> Vec<String> {
        if self.on {
            server.clients()
        } else {
            Vec::new()
        }
    }

    /// Stop the share: the server stops, the address is forgotten and nobody is listed.
    pub fn stop(&mut self, server: &mut dyn ShareServer) {
        if self.on {
            server.stop();
        }
        self.on = false;
        self.address = None;
    }
}

/// The server behind a share (the core's). The app never opens a port itself.
pub trait ShareServer {
    /// The address (host and port) the others connect to for `protocol`.
    fn address(&self, protocol: Protocol) -> String;
    /// Start serving `path` with `protocol`; refused with a sentence when it cannot.
    fn start(&mut self, protocol: Protocol, path: &str, read_only: bool) -> Result<(), String>;
    /// Stop every share of this server.
    fn stop(&mut self);
    /// The people connected now.
    fn clients(&self) -> Vec<String>;
    /// F-SDK-9966: the server asks its OWN card for this share (the core's: protocol, folder, address, who can change files). `Ok(Some((call, card)))`: show the card and start nothing; the person's
    /// answer goes to [`ShareServer::answer`]. The default `Ok(None)` leaves the app's own words and `start` (the made-up server of the tests).
    fn ask(&mut self, _protocol: Protocol, _path: &str, _read_only: bool) -> Result<Option<(String, String)>, String> {
        Ok(None)
    }
    /// F-SDK-9966: the person's answer to the card of [`ShareServer::ask`]: yes starts exactly that share and gives the address, no drops it (`None`).
    fn answer(&mut self, _call: &str, _yes: bool) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// F-SDK-9966: stop only the share of `path`; true when the server did it (the default is false: the app then stops all and starts the others again).
    fn stop_one(&mut self, _path: &str) -> bool {
        false
    }
    /// F-SDK-9966: shares that ended on their own since the last look (their folder or drive is gone, the server ended): the folder and the sentence, said once.
    fn ended(&mut self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// A made-up server for the tests: it counts what was started and keeps a list of connected names.
pub struct MemShareServer {
    host: String,
    running: usize,
    clients: Vec<String>,
}

impl MemShareServer {
    pub fn new(host: &str) -> MemShareServer {
        MemShareServer { host: host.into(), running: 0, clients: Vec::new() }
    }

    /// How many shares are running now.
    pub fn started(&self) -> usize {
        self.running
    }

    /// A person connects (only while a share runs).
    pub fn connect(&mut self, name: &str) {
        if self.running > 0 {
            self.clients.push(name.into());
        }
    }
}

impl ShareServer for MemShareServer {
    fn address(&self, protocol: Protocol) -> String {
        let port = match protocol {
            Protocol::Sftp => 22,
            Protocol::Ftps | Protocol::FtpPlain => 21,
            Protocol::Dlna => 8200,
        };
        format!("{}:{}", self.host, port)
    }

    fn start(&mut self, _protocol: Protocol, _path: &str, _read_only: bool) -> Result<(), String> {
        self.running += 1;
        Ok(())
    }

    fn stop(&mut self) {
        self.running = 0;
        self.clients.clear();
    }

    fn clients(&self) -> Vec<String> {
        self.clients.clone()
    }
}

/// A path is plain: inside the folder, with no `..` part and not absolute.
fn plain(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && !path.split('/').any(|s| s == "..")
}

/// The sentence the person says yes or no to. Refused with a sentence when the share is not allowed as asked.
pub fn ask_text(sw: &ShareSwitch, server: &dyn ShareServer) -> Result<String, String> {
    if !plain(&sw.path) {
        return Err(format!("{} is not a folder inside the place; the share stays inside its folder", sw.path));
    }
    if sw.protocol == Protocol::FtpPlain && !(sw.read_only && sw.local_network) {
        return Err("Plain FTP sends passwords in the clear: it is offered only read only on the local network, or use FTPS".into());
    }
    let access = if sw.effective_read_only() { "The share is read only." } else { "Others can read and change files in it." };
    Ok(format!(
        "Share \"{}\" over {} at {}? {} Connected people are listed on this switch; Stop ends the share.",
        sw.path,
        sw.protocol.name(),
        server.address(sw.protocol),
        access
    ))
}

/// Start the share, but only after the person said yes (`approved`). The address is then kept on the switch.
pub fn turn_on(sw: &mut ShareSwitch, server: &mut dyn ShareServer, approved: bool) -> Result<(), String> {
    if !approved {
        return Err("Not shared: the person did not say yes".into());
    }
    ask_text(sw, server)?;
    server.start(sw.protocol, &sw.path, sw.effective_read_only())?;
    sw.on = true;
    sw.address = Some(server.address(sw.protocol));
    Ok(())
}

/// The sentence said when the drive of a shared folder is unplugged. It stops the share. Empty when the share was off.
pub fn on_unplug(sw: &mut ShareSwitch, server: &mut dyn ShareServer) -> String {
    if !sw.on {
        return String::new();
    }
    sw.stop(server);
    format!("The share of {} stopped because its drive was unplugged.", sw.path)
}

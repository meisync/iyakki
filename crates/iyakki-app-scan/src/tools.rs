//! The chat tools of the Net scan app (F-SDK-923): every button of the screen has a tool that calls the same function. The reads only say what the screen
//! shows; starting a scan, adding a model server, copying an address and every change to the device list ask (the core's approval card is shown before they
//! run), and the account's host policy and the administrator rule hold for a tool as for a key. No tool takes an API key (it goes to the vault from the
//! screen), and a form on screen is the person's to finish.

use core::net::Ipv4Addr;

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::scan::{base_url, human_duration, matches, provider_id, HostInfo, FILTERS};
use iyakki_ui_sdk::toolargs::Args;

use crate::{Network, ScanApp, Step};

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let ip = "{\"type\":\"object\",\"properties\":{\"ip\":{\"type\":\"string\"}},\"required\":[\"ip\"]}";
    let mac = "{\"type\":\"object\",\"properties\":{\"mac\":{\"type\":\"string\"}},\"required\":[\"mac\"]}";
    vec![
        ToolSpec::new("scan_status", "Say whether a scan runs (how far), what the last one found and which network is chosen", none, false),
        ToolSpec::new("scan_networks", "List the networks this machine is on, in the order the screen steps through them (the number is what scan_start takes)", none, false),
        ToolSpec::new("scan_machines", "List the machines the scan found (address, name, what runs on them, a risk flag); filter is one of All, Model servers, Cameras, Media, Devices, Risks", "{\"type\":\"object\",\"properties\":{\"filter\":{\"type\":\"string\"}}}", false),
        ToolSpec::new("scan_machine", "Show one machine of the scan with every service it answers (port, what it is, models, risk, address)", ip, false),
        ToolSpec::new("scan_devices", "List the devices the new-device watch has seen (address, how long ago, trusted or NEW). Anyone may look", none, false),
        ToolSpec::new("scan_stop", "Stop the scan that runs", none, false),
        ToolSpec::new(
            "scan_start",
            "Scan the chosen network (network, a number of scan_networks; default the one on screen) or a typed target (an address, a range 192.168.1.10-50 or a network 192.168.1.0/24). Stays on private addresses; the account's host policy decides; audited",
            "{\"type\":\"object\",\"properties\":{\"network\":{\"type\":\"integer\"},\"target\":{\"type\":\"string\"}}}",
            true,
        ),
        ToolSpec::new(
            "scan_add_model",
            "Add a model server the scan found (Ollama or OpenAI-compatible) to Settings -> Models (administrators). name and model are optional; a server that asks for an API key is added from the screen, where the key goes to the vault",
            "{\"type\":\"object\",\"properties\":{\"ip\":{\"type\":\"string\"},\"port\":{\"type\":\"integer\"},\"name\":{\"type\":\"string\"},\"model\":{\"type\":\"string\"}},\"required\":[\"ip\"]}",
            true,
        ),
        ToolSpec::new("scan_copy_address", "Copy a service's address (for a camera its RTSP address) to the person's copy slot", "{\"type\":\"object\",\"properties\":{\"ip\":{\"type\":\"string\"},\"port\":{\"type\":\"integer\"}},\"required\":[\"ip\"]}", true),
        ToolSpec::new("scan_device_trust", "Trust a device of the new-device watch by its hardware address (administrators)", mac, true),
        ToolSpec::new("scan_devices_trust_all", "Trust every device the new-device watch has not trusted yet (administrators)", none, true),
        ToolSpec::new("scan_device_name", "Give a device of the new-device watch a name (administrators)", "{\"type\":\"object\",\"properties\":{\"mac\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"mac\",\"name\"]}", true),
        ToolSpec::new("scan_device_forget", "Forget a device of the new-device watch: if it comes back it is new again (administrators)", mac, true),
        ToolSpec::new("scan_watch_set", "Turn the new-device watch on or off (on true or false; administrators)", "{\"type\":\"object\",\"properties\":{\"on\":{\"type\":\"boolean\"}},\"required\":[\"on\"]}", true),
    ]
}

fn parse_ip(args: &Args) -> Result<Ipv4Addr, String> {
    let t = args.str("ip").map(str::trim).unwrap_or("");
    t.parse::<Ipv4Addr>().map_err(|_| format!("{} is not an IPv4 address.", if t.is_empty() { "(nothing)" } else { t }))
}

fn host_line(h: &HostInfo) -> String {
    let what: Vec<String> = h.services.iter().take(6).map(|s| format!("{}:{}", s.kind.label(), s.port)).collect();
    format!("{}{} {}{}", h.ip, h.name.as_ref().map(|n| format!(" ({n})")).unwrap_or_default(), what.join(" "), if h.risky() { " [risk]" } else { "" })
}

impl ScanApp {
    fn tool_form_open(&self) -> Result<(), String> {
        if matches!(self.step, Step::Form(..)) {
            return Err("A form is open on screen; the person finishes or closes it first.".into());
        }
        Ok(())
    }

    fn tool_host(&self, ip: Ipv4Addr) -> Result<&HostInfo, String> {
        self.hosts.get(&ip).ok_or_else(|| format!("There is no machine {ip} in the list of this scan."))
    }

    fn tool_admin(&mut self) -> Result<(), String> {
        if self.port.admin() { Ok(()) } else { Err("Only administrators can change the device list.".into()) }
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the calls the screens use.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        self.poll();
        match tool {
            "scan_status" => {
                let net = self.nets.get(self.net_sel).map(|n| n.label.clone()).unwrap_or_default();
                let mut out = if self.running {
                    format!("A scan runs on {net}: {} of {} probes, {} machines so far.", self.progress.0, self.progress.1, self.hosts.len())
                } else if let Some((hosts, services, cancelled)) = self.summary {
                    format!("Scan {}: {hosts} machines, {services} services.", if cancelled { "stopped" } else { "finished" })
                } else {
                    format!("No scan has run yet. The chosen network is {net}.")
                };
                if let Some((s, _)) = &self.status {
                    out.push_str(&format!(" Last: {s}"));
                }
                Ok(out)
            }
            "scan_networks" => Ok(self.nets.iter().enumerate().map(|(i, n)| format!("{i}: {}{}", n.label, if i == self.net_sel { "  (chosen)" } else { "" })).collect::<Vec<_>>().join("\n")),
            "scan_machines" => {
                let f = match args.str("filter").map(str::trim).filter(|f| !f.is_empty()) {
                    None => 0,
                    Some(name) => FILTERS.iter().position(|n| n.eq_ignore_ascii_case(name)).ok_or_else(|| format!("The filter is one of: {}.", FILTERS.join(", ")))?,
                };
                let lines: Vec<String> = self.hosts.values().filter(|h| matches(f, h)).map(host_line).collect();
                if self.hosts.is_empty() {
                    return Ok("No machine was found yet: start a scan.".into());
                }
                if lines.is_empty() {
                    return Ok(format!("No machine matches {}.", FILTERS[f]));
                }
                Ok(lines.join("\n"))
            }
            "scan_machine" => {
                let ip = parse_ip(&args)?;
                let h = self.tool_host(ip)?;
                let mut out = vec![format!("{}{}{}", h.ip, h.name.as_ref().map(|n| format!(" ({n})")).unwrap_or_default(), h.mac.as_ref().map(|m| format!(" {m}")).unwrap_or_default())];
                for s in &h.services {
                    let mut bits = vec![format!("{}/{} {}", s.port, s.proto, s.name)];
                    if !s.detail.is_empty() {
                        bits.push(s.detail.clone());
                    }
                    if !s.models.is_empty() {
                        bits.push(format!("models: {}", s.models.iter().take(12).cloned().collect::<Vec<_>>().join(", ")));
                    }
                    if let Some(r) = &s.risk {
                        bits.push(format!("risk: {r}"));
                    }
                    if let Some(u) = &s.url {
                        bits.push(u.clone());
                    }
                    out.push(bits.join(" - "));
                }
                Ok(out.join("\n"))
            }
            "scan_devices" => {
                let now = self.port.now();
                let rows = self.port.devices();
                if rows.is_empty() {
                    return Ok(format!("No device is listed. The watch is {}.", if self.port.watching() { "on" } else { "off" }));
                }
                let ago = |t: i64| human_duration((now - t).max(0) as u64);
                Ok(rows
                    .iter()
                    .map(|d| format!("{}{} {} on {} first seen {} ago last seen {} ago {}", d.mac, if d.name.is_empty() { String::new() } else { format!(" ({})", d.name) }, d.ip, d.iface, ago(d.first_seen), ago(d.last_seen), if d.trusted { "trusted" } else { "NEW" }))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "scan_stop" => {
                if !self.running {
                    return Ok("No scan is running.".into());
                }
                self.stop();
                Ok("Stopping the scan; it ends with what it found so far.".into())
            }
            "scan_start" => {
                self.tool_form_open()?;
                if self.running {
                    return Err("A scan is already running: scan_stop stops it.".into());
                }
                if let Some(text) = args.str("target").map(str::trim).filter(|t| !t.is_empty()) {
                    let t = self.port.parse_targets(text)?;
                    self.nets.insert(0, Network { label: format!("typed: {text}  ({} addresses)", t.len()), targets: t });
                    self.net_sel = 0;
                } else if let Some(n) = args.uint("network") {
                    if n as usize >= self.nets.len() {
                        return Err(format!("There is no network {n}: scan_networks lists them."));
                    }
                    self.net_sel = n as usize;
                }
                self.step = Step::Scan;
                self.status = None;
                self.start();
                if self.running {
                    let label = self.nets.get(self.net_sel).map(|n| n.label.clone()).unwrap_or_default();
                    Ok(format!("Scanning {label}. scan_status says how far it is."))
                } else {
                    Err(self.status.clone().map(|(s, _)| s).unwrap_or_else(|| "The scan did not start.".into()))
                }
            }
            "scan_add_model" => {
                self.tool_form_open()?;
                let ip = parse_ip(&args)?;
                let h = self.tool_host(ip)?.clone();
                let svc = match args.uint("port") {
                    Some(p) => h.services.iter().find(|s| u64::from(s.port) == p).cloned().ok_or_else(|| format!("There is no service on port {p} of {ip}."))?,
                    None => h.services.iter().find(|s| s.kind.is_model_server()).cloned().ok_or("Only model servers (Ollama and OpenAI-compatible ones) can be added to Models.")?,
                };
                if !svc.kind.is_model_server() {
                    return Err("Only model servers (Ollama and OpenAI-compatible ones) can be added to Models.".into());
                }
                if !self.port.admin() {
                    return Err("Only an administrator can add models. The person copies the address and asks one.".into());
                }
                let id = args.str("name").map(str::trim).filter(|n| !n.is_empty()).map(String::from).unwrap_or_else(|| provider_id(ip, &svc));
                if !id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
                    return Err("The name is lowercase letters, digits, - and _.".into());
                }
                let model = match args.str("model").map(str::trim).filter(|m| !m.is_empty()) {
                    Some(m) if !svc.models.is_empty() && !svc.models.iter().any(|x| x == m) => return Err(format!("{m} is not one of its models: {}.", svc.models.iter().take(12).cloned().collect::<Vec<_>>().join(", "))),
                    Some(m) => m.to_string(),
                    None => svc.models.first().cloned().unwrap_or_default(),
                };
                let address = base_url(ip, &svc);
                self.port.add_model_server(ip, &svc, &id, &address, &model, "")
            }
            "scan_copy_address" => {
                let ip = parse_ip(&args)?;
                let h = self.tool_host(ip)?.clone();
                let svc = match args.uint("port") {
                    Some(p) => h.services.iter().find(|s| u64::from(s.port) == p).cloned().ok_or_else(|| format!("There is no service on port {p} of {ip}."))?,
                    None => h.services.first().cloned().ok_or("That machine answered on no port.")?,
                };
                let url = svc.url.clone().unwrap_or_else(|| format!("{ip}:{}", svc.port));
                self.port.copy_text(&url);
                Ok(format!("Copied {url}"))
            }
            "scan_device_trust" | "scan_device_name" | "scan_device_forget" => {
                self.tool_form_open()?;
                self.tool_admin()?;
                let mac = args.str("mac").map(str::trim).filter(|m| !m.is_empty()).ok_or("Say the device's mac address (mac).")?.to_string();
                match tool {
                    "scan_device_trust" => {
                        self.port.trust(&mac);
                        self.port.audit("netsec.trust", &mac);
                        Ok(format!("{mac} is trusted now."))
                    }
                    "scan_device_name" => {
                        let name = args.str("name").unwrap_or("").to_string();
                        if self.port.rename_device(&mac, &name) { Ok("Renamed.".into()) } else { Err("That device is no longer listed.".into()) }
                    }
                    _ => {
                        self.port.forget_device(&mac);
                        Ok(format!("Forgot {mac}. If it comes back it is new again."))
                    }
                }
            }
            "scan_devices_trust_all" => {
                self.tool_form_open()?;
                self.tool_admin()?;
                let n = self.port.trust_all();
                self.port.audit("netsec.trust_all", &n.to_string());
                Ok(format!("{n} device(s) trusted."))
            }
            "scan_watch_set" => {
                self.tool_form_open()?;
                self.tool_admin()?;
                let on = args.bool("on").ok_or("Say on true or false.")?;
                self.port.set_watching(on);
                self.port.audit("netsec.watch", if on { "on" } else { "off" });
                Ok(if on { "Watching for new devices." } else { "Not watching for new devices." }.into())
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

//! A REAL service started for a test (owner 2026-12-19: "you have hardware, you can start real services"): a separate `python3` process that
//! runs an HTTP server of the standard library on `127.0.0.1` at a port the kernel picked. The test talks to it over a real socket, from a
//! real client; nothing of the server is written in Rust, so a test using it is not a test of itself. The process is killed and waited for
//! when the value is dropped (by its own child handle, never by name).
//!
//! The script gets the served folder (`root/www`) as its first argument and prints one line `PORT <n>` once it listens; [`PyHttp::start`] waits for it.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A running python HTTP service.
pub struct PyHttp {
    child: Child,
    port: u16,
}

/// The standard server of python (`http.server`): static files of the folder, a `HEAD`, ranges not supported.
pub const STATIC_FILES: &str = r#"
import http.server, socketserver, sys, os
os.chdir(sys.argv[1])
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a): pass
socketserver.TCPServer.allow_reuse_address = True
with socketserver.ThreadingTCPServer(("127.0.0.1", 0), H) as s:
    print("PORT", s.server_address[1], flush=True)
    s.serve_forever()
"#;

impl PyHttp {
    /// Starts `script` (python source, written to `root/svc.py`) with `root/www` (made) as its argument and waits for its `PORT n` line. Fails the test loudly when python3 is missing
    /// (unless `IYAKKI_ALLOW_SKIP=1`: then `None`).
    pub fn start(script: &str, root: &Path) -> Option<PyHttp> {
        let have = Command::new("python3").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if !crate::require_or_skip("python3", have) {
            return None;
        }
        let www = root.join("www");
        std::fs::create_dir_all(&www).expect("testkit: the served folder could not be made");
        let file = root.join("svc.py");
        std::fs::write(&file, script).expect("testkit: the service script could not be written");
        let mut child = Command::new("python3").arg("-I").arg(&file).arg(&www).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("testkit: python3 did not start");
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().expect("piped")).read_line(&mut line).expect("testkit: the service said nothing");
        let port = line.trim().strip_prefix("PORT ").and_then(|p| p.parse().ok()).unwrap_or_else(|| panic!("testkit: the service did not say its port: {line:?}"));
        Some(PyHttp { child, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

impl Drop for PyHttp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A real Prometheus (the distribution's `prometheus` program) started on a port of its own with a private data folder, scraping itself every
/// second. Waits until it is ready and its own `up` has a sample. Killed and waited for on drop.
pub struct Prometheus {
    child: Child,
    port: u16,
}

impl Prometheus {
    /// `None` only when `IYAKKI_ALLOW_SKIP=1` and no `prometheus` program is on this machine.
    pub fn start(root: &Path) -> Option<Prometheus> {
        let have = Command::new("prometheus").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if !crate::require_or_skip("prometheus", have) {
            return None;
        }
        let port = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("testkit: bind").local_addr().expect("addr").port();
        let cfg = root.join("prometheus.yml");
        std::fs::write(&cfg, format!("global:\n  scrape_interval: 1s\nscrape_configs:\n  - job_name: self\n    static_configs:\n      - targets: ['127.0.0.1:{port}']\n")).expect("testkit: config");
        let child = Command::new("prometheus")
            .arg(format!("--config.file={}", cfg.display()))
            .arg(format!("--web.listen-address=127.0.0.1:{port}"))
            .arg(format!("--storage.tsdb.path={}", root.join("tsdb").display()))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("testkit: prometheus did not start");
        let p = Prometheus { child, port };
        crate::wait::wait_for_state(std::time::Duration::from_secs(60), || {
            let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("not listening: {e}"))?;
            use std::io::{Read, Write};
            c.write_all(b"GET /api/v1/query?query=up HTTP/1.0\r\nHost: x\r\n\r\n").map_err(|e| e.to_string())?;
            let mut out = String::new();
            c.read_to_string(&mut out).map_err(|e| e.to_string())?;
            if out.contains("\"value\":[") { Ok(()) } else { Err(format!("no sample of up yet: {}", out.lines().last().unwrap_or(""))) }
        });
        Some(p)
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for Prometheus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

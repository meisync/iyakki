//! The command line of the developer namespace (scope `kube:write`, F-K8S-32): `iyakki dev kube apply|create|delete|run|wait|reveal ...`
//! and `iyakki dev kube mine get|logs ...` (without `mine`, `get` and `logs` are the read-only look at the whole cluster).
//!
//! The command line only gathers what the device needs: `-f FILE` or `-f -` is read HERE (the file name never goes to the device),
//! YAML is turned into JSON (a YAML the converter cannot read is refused with the advice to give JSON), and the request is sent to
//! the device, which decides everything: the namespace, the kinds, the checks. A request that waits for an approval on the device's
//! screen is repeated every few seconds until the person has answered or two minutes have gone.

use serde_json::{json, Value};

use super::client::DevClient;

/// Verbs that always go to the developer namespace.
pub const OWN_VERBS: [&str; 8] = ["apply", "create", "delete", "run", "wait", "reveal", "load", "pull"];
/// The most bytes of a manifest file.
pub const MAX_FILE: u64 = 256 * 1024;
/// How often a waiting request is asked again, and how many times (two minutes).
pub const POLL_EVERY_SECS: u64 = 3;
pub const POLL_MAX: u32 = 40;

pub const USAGE: &str = "  kube apply|create -f FILE|-    put Jobs, Deployments, Pods, ConfigMaps, PersistentVolumeClaims and Secrets in YOUR namespace (dev-<this computer>); scope kube:write
  kube delete KIND NAME | -f FILE   |   kube run NAME --image IMG [-- COMMAND...]   |   kube wait KIND NAME --for=condition=Complete [--timeout N]
  kube mine get KIND [NAME] [-o json|name]   |   kube mine logs POD|job/NAME [-c CONTAINER] [--tail N]   |   kube reveal SECRET   (asks on the device's screen)
  kube load PVC --tar FILE [--to FOLDER] [--uid N]   unpack a .tar (pushed with `iyakki dev files push`) into the volume claim, for a build Job; no pod may mount the claim at that moment
  kube pull PVC --from FOLDER --to FILE   pack a result folder of the volume claim as a plain .tar in this computer's folder on the device (then `iyakki dev files pull FILE LOCAL`); no pod may mount the claim";

/// Is this `kube` command for the developer namespace?
pub fn is_own(a: &[String]) -> bool {
    a.first().is_some_and(|v| v == "mine" || OWN_VERBS.contains(&v.as_str()))
}

/// Take `-f X`, `-f=X`, `--filename X` and `--filename=X` out of the arguments.
pub fn split_file_arg(a: &[String]) -> Result<(Vec<String>, Option<String>), String> {
    let mut rest = Vec::new();
    let mut file: Option<String> = None;
    let mut it = a.iter();
    while let Some(x) = it.next() {
        let value = if x == "-f" || x == "--filename" {
            Some(it.next().cloned().ok_or_else(|| format!("{x} needs a file name (or - for the standard input)"))?)
        } else {
            x.strip_prefix("--filename=").or_else(|| x.strip_prefix("-f=")).map(str::to_string)
        };
        match value {
            Some(v) => {
                if file.replace(v).is_some() {
                    return Err("one -f only".into());
                }
            }
            None => rest.push(x.clone()),
        }
    }
    Ok((rest, file))
}

/// A file name that may be read: not empty, no NUL, no `..` part, no address.
pub fn safe_path(p: &str) -> Result<(), String> {
    if p.is_empty() || p.contains('\0') || p.contains("://") {
        return Err("-f takes a file name (or - for the standard input), not an address".into());
    }
    if p.split(['/', '\\']).any(|part| part == "..") {
        return Err("a path with .. is refused: name the file from where you stand".into());
    }
    Ok(())
}

/// Where the manifest text comes from (the real one reads the file system and the standard input; tests use a fake).
pub trait ManifestSource {
    fn read_stdin(&self) -> Result<String, String>;
    /// The text of a regular file of at most [`MAX_FILE`] bytes.
    fn read_file(&self, path: &str) -> Result<String, String>;
}

pub struct RealSource;

impl ManifestSource for RealSource {
    fn read_stdin(&self) -> Result<String, String> {
        use std::io::Read;
        let mut s = String::new();
        std::io::stdin().take(MAX_FILE + 1).read_to_string(&mut s).map_err(|e| format!("the standard input: {e}"))?;
        if s.len() as u64 > MAX_FILE {
            return Err(format!("the manifest is at most {} KiB", MAX_FILE / 1024));
        }
        Ok(s)
    }

    fn read_file(&self, path: &str) -> Result<String, String> {
        let m = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
        if !m.is_file() {
            return Err(format!("{path} is not a regular file"));
        }
        if m.len() > MAX_FILE {
            return Err(format!("{path} is longer than {} KiB", MAX_FILE / 1024));
        }
        std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
    }
}

/// The manifest as JSON text: JSON stays as it is; block YAML (several documents split by `---`) is converted.
pub fn to_json(text: &str) -> Result<String, String> {
    let t = text.trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        return serde_json::from_str::<Value>(t).map(|v| v.to_string()).map_err(|_| "the JSON could not be read".to_string());
    }
    let mut docs: Vec<Value> = Vec::new();
    let mut cur = String::new();
    for line in text.lines().chain(std::iter::once("---")) {
        if line.trim_end() == "---" {
            if !cur.trim().is_empty() {
                let j = iyakki_devtools_engine::convert::yaml_to_json(&cur).map_err(|e| format!("the YAML could not be converted ({e}): give the manifest as JSON (anchors, block text and flow style are not converted)"))?;
                docs.push(serde_json::from_str(&j).map_err(|_| "the YAML could not be converted: give the manifest as JSON".to_string())?);
            }
            cur.clear();
        } else {
            cur.push_str(line);
            cur.push('\n');
        }
    }
    Ok(Value::Array(docs).to_string())
}

/// The request body for the device.
pub fn request(a: &[String], src: &dyn ManifestSource) -> Result<Value, String> {
    let a = if a.first().is_some_and(|v| v == "mine") { &a[1..] } else { a };
    let Some(verb) = a.first() else { return Err(format!("usage:\n{USAGE}")) };
    let (args, file) = split_file_arg(&a[1..])?;
    let manifest = match file.as_deref() {
        None => None,
        Some("-") => Some(to_json(&src.read_stdin()?)?),
        Some(p) => {
            safe_path(p)?;
            Some(to_json(&src.read_file(p)?)?)
        }
    };
    let mut v = json!({ "verb": verb, "args": args });
    if let Some(m) = manifest {
        v["manifest"] = json!(m);
    }
    Ok(v)
}

/// Ask the device; a request that waits for the person at the device's screen is repeated until answered. `call` sends the body.
pub fn drive(body: &Value, call: &dyn Fn(&Value) -> Result<Value, String>, sleep: &dyn Fn(u64), out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut said = false;
    for _ in 0..POLL_MAX {
        let v = call(body)?;
        if v["pending"] == true {
            if !said {
                out(v["text"].as_str().unwrap_or("Waiting for approval on the device's screen."));
                said = true;
            }
            sleep(POLL_EVERY_SECS);
            continue;
        }
        let text = v["text"].as_str().unwrap_or("").trim_end_matches('\n');
        if !text.is_empty() {
            out(text);
        }
        if v["truncated"] == true {
            out("(the answer was cut)");
        }
        return match v["code"].as_i64() {
            Some(0) | None => Ok(()),
            Some(c) => Err(format!("the command exited with {c}")),
        };
    }
    Err("nobody answered the request on the device's screen in two minutes: run the command again when the person is there".into())
}

pub fn run(a: &[String], connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let body = request(a, &RealSource)?;
    let c = connect()?;
    drive(&body, &|b| c.call("POST", "/v1/dev/kubew", &[], b.to_string().as_bytes()), &|s| std::thread::sleep(std::time::Duration::from_secs(s)), out)
}

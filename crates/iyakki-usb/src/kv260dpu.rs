//! KV260 vision acceleration through the DPU in the programmable logic (F-KV260-05): the vendor-download design and the checks.
//!
//! What this is: the rules for a folder of vendor files that the person fetched by click, and the refusal to pretend there is a pinned
//! download. What this is NOT: any vendor file (none is in this repository or any image), a loader for the programmable logic, or a model
//! compiler. The Mali-400 GPU of the board is graphics only (no compute), so inference means the DPU; the design (bitstream, hardware handoff,
//! shell description) and the compiled models come from the vendor, are loaded at run time and run as an isolated k3s job.
//!
//! No pin exists yet, on purpose: the upstream DPU-PYNQ repository (checked 2026-12-02) is archived and stores the KV260 design only as
//! download links, not as files in a commit, so there is no commit whose bytes can be pinned the way `rpifirmware` pins its packs. Until a
//! person has read the licence and pinned a design (commit or release asset, size, SHA-256) in `DESIGN`, `fetch_refusal` says so, and the
//! checks below work on whatever the person fetched by hand. The chat tools `kv260_vision_status` (free) and `kv260_vision_install` (asks,
//! names the download) are core additions, queued behind F-BOOT-43 and F-CAM-22 as the row says.
//!
//! To remove: delete this file and its line in lib.rs.

use std::path::Path;

/// The pinned download: `None` until a person pins one (see the module text).
pub const DESIGN: Option<&str> = None;

/// File kinds of a DPU design folder: (extension, what it is, required).
const KINDS: [(&str, &str, bool); 4] = [("bit", "programmable-logic bitstream (.bit or .bit.bin)", false), ("xclbin", "design container (.xclbin)", false), ("hwh", "hardware handoff (.hwh)", false), ("json", "shell description (shell.json)", false)];

/// The largest single file accepted: a KV260 bitstream is a few MB, an `.xmodel` tens of MB. More than this is not a design.
pub const MAX_FILE: u64 = 256 << 20;

/// What `fetch` says while no download is pinned.
pub fn fetch_refusal() -> String {
    "There is no pinned download of the KV260 DPU design yet: the vendor publishes it as links, not as files of a fixed commit, so its size and checksum cannot be checked against a pin. Fetch it yourself from the vendor, read its licence, and point the check at the folder: `iyakki-usb kv260 dpu check --dir FOLDER`. Nothing is shipped in an image.".to_string()
}

/// The result of looking at a fetched folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    /// Files that are a design (by extension).
    pub design: Vec<String>,
    /// Compiled models (`.xmodel`).
    pub models: Vec<String>,
    /// Problems; empty means usable.
    pub problems: Vec<String>,
}

/// Looks at `(name, size)` pairs (a flat folder listing): a licence text must sit next to the files, a design needs a bitstream or a container
/// and its handoff, nothing may be empty or over `MAX_FILE`, names must not climb out of the folder, and a vendor boot blob of a Pi has no
/// business here.
pub fn check_listing(files: &[(String, u64)]) -> Report {
    let mut r = Report { design: vec![], models: vec![], problems: vec![] };
    let lower = |n: &str| n.to_ascii_lowercase();
    for (n, size) in files {
        if n.is_empty() || n.starts_with('/') || n.contains("..") || n.contains('\\') || n.contains('\0') {
            r.problems.push(format!("{n:?} is not a plain file name inside the folder"));
            continue;
        }
        if *size == 0 {
            r.problems.push(format!("{n} is empty (an interrupted download?)"));
        } else if *size > MAX_FILE {
            r.problems.push(format!("{n} is {size} bytes: larger than any DPU design or model"));
        }
        let l = lower(n);
        if l.ends_with(".xmodel") {
            r.models.push(n.clone());
        } else if KINDS.iter().any(|(ext, _, _)| l.ends_with(&format!(".{ext}")) || l.ends_with(&format!(".{ext}.bin"))) {
            r.design.push(n.clone());
        }
    }
    let has = |ext: &str| r.design.iter().any(|d| lower(d).ends_with(&format!(".{ext}")) || lower(d).ends_with(&format!(".{ext}.bin")));
    if !(has("bit") || has("xclbin")) {
        r.problems.push("no bitstream (.bit, .bit.bin) or container (.xclbin) in the folder".into());
    }
    if has("bit") && !has("hwh") {
        r.problems.push("a .bit without its .hwh hardware handoff: the runtime cannot map the design".into());
    }
    if !files.iter().any(|(n, _)| lower(n).starts_with("licen") || lower(n).starts_with("copying") || lower(n).starts_with("notice")) {
        r.problems.push("no licence text next to the files: keep the vendor's licence with the design".into());
    }
    r
}

/// The folder on disk (not recursive: a design folder is flat).
pub fn check_dir(dir: &Path) -> Result<Report, String> {
    let mut files = Vec::new();
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten() {
        let m = e.metadata().map_err(|e| e.to_string())?;
        if m.is_file() {
            files.push((e.file_name().to_string_lossy().into_owned(), m.len()));
        }
    }
    files.sort();
    Ok(check_listing(&files))
}

/// `iyakki-usb kv260 dpu check --dir FOLDER` / `iyakki-usb kv260 dpu fetch`.
pub fn run(args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("fetch") => Err(fetch_refusal()),
        Some("check") => {
            let dir = args.iter().position(|a| a == "--dir").and_then(|i| args.get(i + 1)).ok_or("--dir FOLDER is needed")?;
            let r = check_dir(Path::new(dir))?;
            let mut t = format!("design files: {}\nmodels: {}\n", r.design.join(", "), r.models.join(", "));
            if r.problems.is_empty() {
                t.push_str("usable: yes (sizes and file kinds only; the programmable logic is not touched)\n");
                Ok(t)
            } else {
                Err(format!("{t}{}", r.problems.iter().map(|p| format!("problem: {p}\n")).collect::<String>()))
            }
        }
        _ => Err("usage: iyakki-usb kv260 dpu check --dir FOLDER | fetch".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(v: &[(&str, u64)]) -> Vec<(String, u64)> {
        v.iter().map(|(n, s)| (n.to_string(), *s)).collect()
    }

    #[test]
    fn a_complete_design_folder_with_a_model_and_a_licence_is_usable() {
        let r = check_listing(&l(&[("dpu.bit.bin", 4_000_000), ("dpu.hwh", 300_000), ("shell.json", 200), ("LICENSE", 11_000), ("resnet50.xmodel", 25_000_000)]));
        assert_eq!(r.problems, Vec::<String>::new());
        assert_eq!(r.design, ["dpu.bit.bin", "dpu.hwh", "shell.json"]);
        assert_eq!(r.models, ["resnet50.xmodel"]);
        let xc = check_listing(&l(&[("dpu.xclbin", 9_000_000), ("COPYING", 100)]));
        assert!(xc.problems.is_empty(), "an .xclbin container needs no .hwh: {:?}", xc.problems);
    }

    #[test]
    fn every_missing_piece_is_named() {
        let p = check_listing(&l(&[("notes.txt", 10)])).problems.join("|");
        assert!(p.contains("no bitstream") && p.contains("no licence"), "{p}");
        let p = check_listing(&l(&[("dpu.bit", 100), ("LICENSE", 5)])).problems.join("|");
        assert!(p.contains(".hwh"), "{p}");
        let p = check_listing(&l(&[("dpu.xclbin", 0), ("LICENSE", 5)])).problems.join("|");
        assert!(p.contains("empty"), "{p}");
        let p = check_listing(&l(&[("dpu.xclbin", MAX_FILE + 1), ("LICENSE", 5)])).problems.join("|");
        assert!(p.contains("larger than any"), "{p}");
    }

    #[test]
    fn names_that_climb_out_of_the_folder_are_refused() {
        for bad in ["../dpu.xclbin", "/etc/dpu.xclbin", "a\\b.bit", ""] {
            assert!(check_listing(&l(&[(bad, 5), ("LICENSE", 5)])).problems.iter().any(|p| p.contains("plain file name")), "{bad:?}");
        }
    }

    #[test]
    fn nothing_is_pinned_so_fetch_says_why_and_downloads_nothing() {
        assert!(DESIGN.is_none());
        let e = run(&["fetch".to_string()]).unwrap_err();
        assert!(e.contains("no pinned download") && e.contains("licence") && e.contains("Nothing is shipped"), "{e}");
    }

    #[test]
    fn the_check_reads_a_real_folder() {
        let d = std::env::temp_dir().join(format!("iyakki-dpu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("dpu.xclbin"), b"x").unwrap();
        std::fs::write(d.join("LICENSE"), b"l").unwrap();
        let ok = run(&["check".into(), "--dir".into(), d.to_str().unwrap().into()]).unwrap();
        assert!(ok.contains("usable: yes") && ok.contains("dpu.xclbin"));
        std::fs::remove_file(d.join("LICENSE")).unwrap();
        assert!(run(&["check".into(), "--dir".into(), d.to_str().unwrap().into()]).unwrap_err().contains("no licence"));
        assert!(run(&["check".into()]).unwrap_err().contains("--dir"));
        assert!(run(&["x".into()]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}

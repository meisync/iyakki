//! F-SDK-9997a: what the core does with a file the person agreed to save from an embedded browser view: one plain file name made from the
//! address, and a write into the person's downloads folder that never covers an older file and never sets an execute bit.

use std::path::Path;

use iyakki_web::url::Url;

/// The most bytes one saved file may have (the card refuses a bigger one in words).
pub const MAX_DOWNLOAD: usize = 64 << 20;

/// One plain file name for an address: the last part of the path (percent codes read), without separators, control characters or a leading dot,
/// at most 120 characters; `download` when the path has no last part.
pub fn file_name_of(url: &Url) -> String {
    let last = url.path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("");
    let raw = unpercent(last);
    let plain: String = raw.chars().map(|c| if c.is_control() || c == '/' || c == '\\' { '_' } else { c }).collect();
    let plain = plain.trim_start_matches('.').trim();
    if plain.is_empty() {
        return "download".into();
    }
    plain.chars().take(120).collect()
}

fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Write `bytes` as `name` into `dir` (made when missing) and say the name it got (`name (1).ext` when `name` is taken). The file has no execute bit.
pub fn save_into_folder(dir: &Path, name: &str, bytes: &[u8]) -> Result<String, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if name.is_empty() || name.starts_with('.') || name.chars().any(|c| c.is_control() || c == '/' || c == '\\') {
        return Err("that is not a plain file name".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("the downloads folder could not be made: {e}"))?;
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for n in 0..1000u32 {
        let candidate = if n == 0 { name.to_string() } else { format!("{stem} ({n}){ext}") };
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(dir.join(&candidate)) {
            Ok(mut f) => {
                f.write_all(bytes).and_then(|()| f.sync_all()).map_err(|e| format!("the file could not be written: {e}"))?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("the file could not be made: {e}")),
        }
    }
    Err("too many files with that name".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-dl-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_name_is_the_last_path_part_made_plain() {
        let n = |s: &str| file_name_of(&Url::parse(s).unwrap());
        assert_eq!(n("https://a.org/x/f.zip"), "f.zip");
        assert_eq!(n("https://a.org/x/f.zip?id=3#top"), "f.zip");
        assert_eq!(n("https://a.org/x/.hidden"), "hidden");
        assert_eq!(n("https://a.org/"), "download");
        assert_eq!(n("https://a.org/a%2Fb.txt"), "a_b.txt");
        assert!(!n("https://a.org/a%07b").contains('\u{7}'));
        assert!(n(&format!("https://a.org/{}", "x".repeat(400))).chars().count() <= 120);
    }

    #[test]
    fn a_file_lands_in_the_folder_never_over_an_older_one_and_without_an_execute_bit() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("save");
        let first = save_into_folder(&d, "f.zip", b"one").unwrap();
        let second = save_into_folder(&d, "f.zip", b"two").unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("f.zip", "f (1).zip"));
        assert_eq!(std::fs::read(d.join("f.zip")).unwrap(), b"one");
        assert_eq!(std::fs::read(d.join("f (1).zip")).unwrap(), b"two");
        assert_eq!(std::fs::metadata(d.join("f.zip")).unwrap().permissions().mode() & 0o111, 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_name_that_is_not_one_plain_file_is_refused_and_nothing_is_written() {
        let d = tmp("bad");
        for bad in ["", ".x", "a/b", "a\\b", "a\u{7}b", ".."] {
            assert!(save_into_folder(&d, bad, b"x").is_err(), "{bad:?}");
        }
        assert!(!d.exists() || std::fs::read_dir(&d).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}

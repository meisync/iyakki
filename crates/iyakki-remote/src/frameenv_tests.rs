//! F-SDK-9997: the core's side of a frame download: the file lands in the Downloads folder of the person's home, never over an older file, never outside
//! that folder, never with an execute bit. Test first: these failed before `save_download` was written.
use super::*;
use std::path::PathBuf;

struct Quiet;
impl iyakki_agent_api::AuditApi for Quiet {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, _user: &str, _event: &str, _detail: &str) {}
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _n: usize) -> Vec<String> {
        Vec::new()
    }
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyk-fenv-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn env(root: &std::path::Path) -> CoreFrameEnv {
    let r = root.to_path_buf();
    CoreFrameEnv::new(root, Arc::new(Quiet)).with_downloads(Arc::new(move |who: &str| r.join("homes").join(who)))
}

#[test]
fn a_download_lands_in_the_downloads_folder_of_that_persons_home_without_an_execute_bit() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp("lands");
    let e = env(&d);
    assert_eq!(e.save_download("ann", "report.pdf", b"%PDF").unwrap(), "Downloads/report.pdf");
    let f = d.join("homes/ann/Downloads/report.pdf");
    assert_eq!(std::fs::read(&f).unwrap(), b"%PDF");
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o111, 0, "a downloaded file is never made executable");
    assert!(!d.join("homes/bob").exists(), "another person's home is not touched");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_with_the_same_name_is_never_overwritten_the_new_one_gets_a_number() {
    let d = temp("same");
    let e = env(&d);
    e.save_download("ann", "a.zip", b"one").unwrap();
    assert_eq!(e.save_download("ann", "a.zip", b"two").unwrap(), "Downloads/a (1).zip");
    assert_eq!(e.save_download("ann", "a.zip", b"three").unwrap(), "Downloads/a (2).zip");
    assert_eq!(std::fs::read(d.join("homes/ann/Downloads/a.zip")).unwrap(), b"one");
    assert_eq!(std::fs::read(d.join("homes/ann/Downloads/a (2).zip")).unwrap(), b"three");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_name_with_a_separator_or_dots_is_refused_even_when_the_frame_should_have_cleaned_it() {
    let d = temp("names");
    let e = env(&d);
    for bad in ["../x", "a/b", "..", ".", "", ".hidden", "a\0b", "a\\b"] {
        assert!(e.save_download("ann", bad, b"x").is_err(), "{bad:?}");
    }
    assert!(e.save_download("../ann", "a.txt", b"x").is_err(), "a person name is not a path");
    assert!(!d.join("x").exists() && !d.join("homes/x").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn without_a_home_wired_the_machine_says_it_keeps_no_downloads() {
    let d = temp("none");
    let e = CoreFrameEnv::new(&d, Arc::new(Quiet));
    assert!(e.save_download("ann", "a.txt", b"x").unwrap_err().contains("keeps no downloads"));
    let _ = std::fs::remove_dir_all(&d);
}

// ---- F-SDK-1751: a file for a form's file field is read from the person's own home, through the core ----

#[test]
fn an_upload_is_read_only_from_the_persons_own_home_and_never_through_a_dotdot_a_link_or_a_big_file() {
    let d = temp("upload");
    let e = env(&d);
    let home = d.join("homes/ann");
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Documents/cv.txt"), b"my cv").unwrap();
    std::fs::create_dir_all(d.join("homes/bob")).unwrap();
    std::fs::write(d.join("homes/bob/secret.txt"), b"bob's").unwrap();
    std::fs::write(d.join("outside.txt"), b"outside").unwrap();
    assert_eq!(e.read_upload("ann", "Documents/cv.txt").unwrap(), ("cv.txt".to_string(), b"my cv".to_vec()));
    for bad in ["../bob/secret.txt", "/etc/passwd", "Documents/../../bob/secret.txt", "", "Documents"] {
        assert!(e.read_upload("ann", bad).is_err(), "{bad} is refused");
    }
    std::os::unix::fs::symlink(d.join("outside.txt"), home.join("Documents/link.txt")).unwrap();
    assert!(e.read_upload("ann", "Documents/link.txt").unwrap_err().contains("outside"), "a link out of the home is refused");
    std::fs::write(home.join("big.bin"), vec![0u8; 5_000_001]).unwrap();
    assert!(e.read_upload("ann", "big.bin").unwrap_err().contains("larger"), "a big file is refused before it is read");
    assert!(e.read_upload("../ann", "Documents/cv.txt").is_err(), "not a person's name");
    let _ = std::fs::remove_dir_all(&d);
}

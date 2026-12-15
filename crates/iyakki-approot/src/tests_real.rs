//! F-SDK-9902 / F-SDK-9403: the exact commands of the real container kernel, over a recording runner (no device). To remove: delete with `real_kernel.rs`.

use super::*;
use crate::container::{ContainerKernel, Containers};
use crate::real_kernel::{CommandKernel, CryptBackend, Runner};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Rec(Arc<Mutex<Vec<String>>>);
impl Runner for Rec {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        self.0.lock().unwrap().push(format!("{program} {}", args.join(" ")));
        match (program, args.first()) {
            ("losetup", Some(&"--find")) => Ok("/dev/loop7".into()),
            _ => Ok(String::new()),
        }
    }
}
#[derive(Clone, Default)]
struct Crypt(Arc<Mutex<Vec<String>>>);
impl CryptBackend for Crypt {
    fn open(&self, dev: &str, name: &str, key: &[u8], sectors: u64) -> Result<String, String> {
        self.0.lock().unwrap().push(format!("crypt-open {dev} {name} keylen={} sectors={sectors}", key.len()));
        Ok(format!("/dev/mapper/{name}"))
    }
    fn close(&self, name: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(format!("crypt-close {name}"));
        Ok(())
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-approot-real-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_container_file_is_private_sparse_and_never_made_over_another() {
    let d = dir("file");
    let k = CommandKernel::new(Rec::default(), Crypt::default());
    k.make_file(&d.join("c.img"), 8 << 20).unwrap();
    use std::os::unix::fs::PermissionsExt;
    let m = std::fs::metadata(d.join("c.img")).unwrap();
    assert_eq!((m.len(), m.permissions().mode() & 0o777), (8 << 20, 0o600));
    assert!(k.make_file(&d.join("c.img"), 1 << 20).is_err(), "an existing file is never overwritten");
}

#[test]
fn an_encrypted_compressed_folder_runs_these_exact_commands_in_this_order_and_the_key_is_in_none() {
    let d = dir("order");
    let rec = Rec::default();
    let crypt = Crypt::default();
    let kernel = CommandKernel::new(rec.clone(), crypt.clone());
    let key = [7u8; 64];
    let file = d.join("c.img");
    kernel.make_file(&file, 4 << 20).unwrap();
    let dev = kernel.attach(&file).unwrap();
    kernel.crypt_format(&dev, &key).unwrap();
    let mapped = kernel.crypt_open(&dev, "iyakki-app-notes", &key).unwrap();
    kernel.mkfs(&mapped, "btrfs").unwrap();
    kernel.mount(&mapped, Path::new("/home/x/.data/notes"), "btrfs", "compress=zstd:3").unwrap();
    kernel.unmount(Path::new("/home/x/.data/notes")).unwrap();
    kernel.crypt_close("iyakki-app-notes").unwrap();
    kernel.detach(&dev).unwrap();
    let cmds = rec.0.lock().unwrap().clone();
    assert_eq!(
        cmds,
        vec![
            format!("losetup --find --show {}", file.display()),
            "mkfs.btrfs -q -f /dev/mapper/iyakki-app-notes".to_string(),
            "mount -t btrfs -o compress=zstd:3 /dev/mapper/iyakki-app-notes /home/x/.data/notes".to_string(),
            "umount /home/x/.data/notes".to_string(),
            "losetup -d /dev/loop7".to_string(),
        ]
    );
    assert_eq!(crypt.0.lock().unwrap().clone(), vec!["crypt-open /dev/loop7 iyakki-app-notes keylen=64 sectors=8192".to_string(), "crypt-close iyakki-app-notes".to_string()]);
    assert!(!cmds.join(" ").contains('\u{7}'), "the key is not in a command line");
}

#[test]
fn ext4_has_no_options_flag_and_a_name_that_is_not_a_plain_device_is_refused_before_any_command() {
    let rec = Rec::default();
    let k = CommandKernel::new(rec.clone(), Crypt::default());
    k.mkfs("/dev/loop3", "ext4").unwrap();
    k.mount("/dev/loop3", Path::new("/m"), "ext4", "").unwrap();
    assert_eq!(rec.0.lock().unwrap().clone(), vec!["mkfs.ext4 -q -F /dev/loop3".to_string(), "mount -t ext4 /dev/loop3 /m".to_string()]);
    for bad in ["/etc/passwd", "/dev/sda", "/dev/loop", "/dev/loop3; rm", "/dev/mapper/../x"] {
        assert!(k.mkfs(bad, "ext4").is_err() && k.mount(bad, Path::new("/m"), "ext4", "").is_err() && k.detach(bad).is_err(), "{bad}");
    }
    assert!(k.mkfs("/dev/loop3", "ntfs").is_err());
    assert_eq!(rec.0.lock().unwrap().len(), 2, "nothing more ran");
    assert!(k.crypt_format("/dev/loop3", &[1u8; 5]).is_err(), "a short key fails at the first step");
}

#[test]
fn the_whole_open_and_close_runs_through_containers_in_the_order_of_the_plan() {
    let h = dir("whole");
    let r = Roots::new(&h);
    r.ensure("notes").unwrap();
    r.set_quota("notes", &Quota { total: Some(32 << 20), folders: vec![] }).unwrap();
    let rec = Rec::default();
    let crypt = Crypt::default();
    let c = Containers::new(Roots::new(&h), Box::new(CommandKernel::new(rec.clone(), crypt.clone())));
    c.open("notes", StorageMode::Encrypted, Some(&[9u8; 64])).unwrap();
    assert!(c.is_open("notes"));
    c.close_all().unwrap();
    let cmds = rec.0.lock().unwrap().clone();
    let progs: Vec<&str> = cmds.iter().map(|s| s.split(' ').next().unwrap()).collect();
    assert_eq!(progs, ["losetup", "mkfs.ext4", "mount", "umount", "losetup"]);
    assert_eq!(crypt.0.lock().unwrap().len(), 2, "dm-crypt opened and closed");
}

// ------------------------------------------------------------------------------------------------------------ F-SDK-9905: an export before a delete

#[test]
fn the_export_copies_every_file_of_the_root_keeps_the_folders_and_follows_no_link() {
    let h = dir("export");
    let roots = Roots::new(&h);
    let root = roots.ensure("notes").unwrap();
    root.write("document/a.txt", b"hello").unwrap();
    root.write("photo/b.bin", &[1u8; 10]).unwrap();
    // a link that leads out of the root is never followed or copied
    let outside = h.join("secret.txt");
    std::fs::write(&outside, b"nope").unwrap();
    std::os::unix::fs::symlink(&outside, h.join(".data/notes/document/leak")).unwrap();
    let out = h.join("Documents");
    let e = roots.export("notes", &out).unwrap();
    assert_eq!((e.files, e.bytes), (2, 15));
    assert_eq!(e.folder, out.join("notes-data"));
    assert_eq!(std::fs::read(e.folder.join("document/a.txt")).unwrap(), b"hello");
    assert!(!e.folder.join("document/leak").exists());
    // a second export never goes over the first
    assert_eq!(roots.export("notes", &out).unwrap().folder, out.join("notes-data-2"));
    // a kept root can be exported too; a name that walks out and an unknown app are refused
    roots.remove("notes", &RemoveData::Keep).unwrap();
    assert_eq!(roots.export("notes", &out).unwrap().files, 2);
    assert_eq!(roots.export("../x", &out), Err(RootError::BadId));
    assert_eq!(roots.export("nothing", &out), Err(RootError::NoRoot));
}

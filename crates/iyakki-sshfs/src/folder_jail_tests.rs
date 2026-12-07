//! F-SDK-9966 (written first): the jail of ONE shared folder. A share of `home/Music` shows that folder as `/` and nothing else: not the home above it, not a link that leads out, not a
//! hidden name; and read only means nothing can be written, made, renamed or removed.

use std::io::Read;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use crate::sftp_fs::{folder_jail, FsErr, Jail};
use crate::sftp_proto::*;

/// `home/Music` is the shared folder; the rest of the home, a link out and a hidden file sit around it.
fn rig(tag: &str, writable: bool) -> (PathBuf, Jail) {
    let root = std::fs::canonicalize(crate::testdir::unique("fshare", tag)).unwrap();
    let home = root.join("home");
    let music = home.join("Music");
    std::fs::create_dir_all(music.join("album")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(music.join("song.mp3"), "la la").unwrap();
    std::fs::write(music.join("album/track.mp3"), "track").unwrap();
    std::fs::write(music.join(".hidden"), "do not show").unwrap();
    std::fs::write(home.join("Documents/tax.txt"), "TOP SECRET").unwrap();
    std::fs::write(home.join("top.txt"), "above the share").unwrap();
    symlink(home.join("Documents"), music.join("link_out")).unwrap();
    symlink(home.join("Documents/tax.txt"), music.join("file_link")).unwrap();
    symlink("../top.txt", music.join("rel_link")).unwrap();
    symlink(music.join("album"), music.join("link_in")).unwrap();
    let j = folder_jail(&music, writable).unwrap();
    (home, j)
}

fn read_all(j: &Jail, v: &str) -> Result<String, FsErr> {
    let (mut f, _) = j.open(v, OPEN_READ, &Attrs::default())?;
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(|e| FsErr::Failure(e.to_string()))?;
    Ok(s)
}

fn names(j: &Jail, v: &str) -> Vec<String> {
    j.list(v).unwrap().into_iter().map(|(n, _, _)| n).collect()
}

#[test]
fn the_shared_folder_is_the_root_and_the_home_above_it_does_not_exist() {
    let (_home, j) = rig("root", false);
    let top = names(&j, "/");
    assert!(top.contains(&"song.mp3".to_string()) && top.contains(&"album".to_string()), "{top:?}");
    assert_eq!(read_all(&j, "/song.mp3").unwrap(), "la la");
    assert_eq!(read_all(&j, "/album/track.mp3").unwrap(), "track");
    // the neighbours of the folder are not there, however the path is written
    for bad in ["/../top.txt", "/../Documents/tax.txt", "/album/../../top.txt", "//../../Documents", "/../../../../etc/passwd", "/Documents/tax.txt", "/home/top.txt"] {
        assert!(read_all(&j, bad).is_err(), "{bad} must not be readable");
    }
    assert!(j.list("/../Documents").map(|l| l.iter().any(|(n, _, _)| n == "tax.txt")) != Ok(true), "the sibling folder is not listed");
}

#[test]
fn a_link_that_leads_out_of_the_folder_is_not_followed_and_a_link_inside_is() {
    let (_home, j) = rig("links", false);
    for bad in ["/link_out/tax.txt", "/file_link", "/rel_link"] {
        assert!(read_all(&j, bad).is_err(), "{bad} leads out of the share");
    }
    assert!(!names(&j, "/").iter().any(|n| n == "link_out" || n == "file_link" || n == "rel_link") || j.list("/link_out").is_err(), "a link out lists nothing");
    assert_eq!(read_all(&j, "/link_in/track.mp3").unwrap(), "track", "a link that stays inside the folder works");
}

#[test]
fn a_hidden_name_is_neither_listed_nor_read() {
    let (_home, j) = rig("hidden", true);
    assert!(!names(&j, "/").iter().any(|n| n.starts_with('.')), "{:?}", names(&j, "/"));
    assert!(read_all(&j, "/.hidden").is_err());
    // and none can be made through the share either
    let a = Attrs::default();
    assert!(j.open("/.new", OPEN_WRITE | OPEN_CREAT, &a).is_err());
    assert!(j.mkdir("/.dir", &a).is_err());
}

#[test]
fn read_only_means_nothing_is_written_made_renamed_or_removed() {
    let (home, j) = rig("ro", false);
    let a = Attrs::default();
    assert_eq!(j.open("/song.mp3", OPEN_WRITE, &a).err(), Some(FsErr::Denied));
    assert!(j.open("/new.txt", OPEN_WRITE | OPEN_CREAT, &a).is_err());
    assert!(j.mkdir("/made", &a).is_err());
    assert!(j.remove("/song.mp3").is_err());
    assert!(j.rename("/song.mp3", "/other.mp3").is_err());
    assert!(j.rmdir("/album").is_err());
    assert!(home.join("Music/song.mp3").exists() && !home.join("Music/new.txt").exists() && !home.join("Music/made").exists());
}

#[test]
fn a_writable_share_changes_files_inside_the_folder_only() {
    let (home, j) = rig("rw", true);
    let a = Attrs::default();
    assert!(j.mkdir("/made", &a).is_ok());
    assert!(home.join("Music/made").is_dir());
    assert!(j.open("/new.txt", OPEN_WRITE | OPEN_CREAT, &a).is_ok());
    assert!(home.join("Music/new.txt").exists());
    assert!(j.remove("/new.txt").is_ok());
    // nothing above or beside it, nor through a link out
    assert!(j.open("/../escape.txt", OPEN_WRITE | OPEN_CREAT, &a).is_ok(), "a `..` is clamped to the root, as in a chroot");
    assert!(home.join("Music/escape.txt").exists() && !home.join("escape.txt").exists(), "the file landed inside the share");
    assert!(j.open("/link_out/planted.txt", OPEN_WRITE | OPEN_CREAT, &a).is_err());
    assert!(!home.join("Documents/planted.txt").exists());
    assert!(j.remove("/file_link").is_err() || home.join("Documents/tax.txt").exists(), "the file behind a link out survives");
    assert!(home.join("Documents/tax.txt").exists() && home.join("top.txt").exists());
    assert!(j.rename("/song.mp3", "/../moved.mp3").is_err() || home.join("Music/moved.mp3").exists() && !home.join("moved.mp3").exists());
}

#[test]
fn a_folder_that_is_not_there_or_is_a_file_cannot_be_shared() {
    let root = std::fs::canonicalize(crate::testdir::unique("fshare", "bad")).unwrap();
    std::fs::write(root.join("f.txt"), "x").unwrap();
    assert!(folder_jail(&root.join("nope"), false).is_err());
    assert!(folder_jail(&root.join("f.txt"), false).is_err());
    assert!(folder_jail(std::path::Path::new("/"), false).is_err(), "the whole disk is never a share");
}

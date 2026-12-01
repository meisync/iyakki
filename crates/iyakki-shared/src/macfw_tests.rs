use super::*;

#[test]
fn test_no_bcm4364_file() {
    assert_eq!(NO_BCM4364_FILE, "This Mac's Bluetooth chip has no firmware file in macOS: the controller runs in its ROM state (limited); a USB Bluetooth adapter is the reliable option");
}

#[test]
fn test_notice() {
    assert_eq!(NOTICE, "These files are Apple's. They stay on this machine, are never uploaded and are not part of IYAKKI.");
}

#[test]
fn test_chat_prompt_exists() {
    assert!(!CHAT_PROMPT.is_empty());
}

#[test]
fn test_source_from_args_download() {
    let args = vec!["--source".into(), "download".into()];
    let source = Source::from_args(&args).unwrap();
    assert_eq!(source, Source::Download);
}

#[test]
fn test_source_from_args_image() {
    let args = vec!["--source".into(), "image".into(), "--path".into(), "/home/pat/image.dmg".into()];
    let source = Source::from_args(&args).unwrap();
    assert_eq!(source, Source::Image("/home/pat/image.dmg".into()));
}

#[test]
fn test_source_from_args_image_missing_path() {
    let args = vec!["--source".into(), "image".into()];
    let result = Source::from_args(&args);
    assert!(result.is_err());
    assert_eq!(result.unwrap_err(), "--source image needs --path <disk image file>");
}

#[test]
fn test_source_from_args_folder() {
    let args = vec!["--source".into(), "folder".into(), "--path".into(), "/home/pat/folder".into()];
    let source = Source::from_args(&args).unwrap();
    assert_eq!(source, Source::Folder("/home/pat/folder".into()));
}

#[test]
fn test_source_from_args_folder_missing_path() {
    let args = vec!["--source".into(), "folder".into()];
    let result = Source::from_args(&args);
    assert!(result.is_err());
    assert_eq!(result.unwrap_err(), "--source folder needs --path <folder>");
}

#[test]
fn test_source_from_args_unknown_source() {
    let args = vec!["--source".into(), "unknown".into()];
    let result = Source::from_args(&args);
    assert!(result.is_err());
    assert_eq!(result.unwrap_err(), "unknown source `unknown` (download, image or folder)");
}

#[test]
fn test_source_args_download() {
    let source = Source::Download;
    let args = source.args();
    assert_eq!(args, vec!["--source", "download"]);
}

#[test]
fn test_source_args_image() {
    let source = Source::Image("/home/pat/image.dmg".into());
    let args = source.args();
    assert_eq!(args, vec!["--source", "image", "--path", "/home/pat/image.dmg"]);
}

#[test]
fn test_source_args_folder() {
    let source = Source::Folder("/home/pat/folder".into());
    let args = source.args();
    assert_eq!(args, vec!["--source", "folder", "--path", "/home/pat/folder"]);
}

#[test]
fn test_source_words_download() {
    let source = Source::Download;
    assert_eq!(source.words(), "Apple's recovery image for this Mac");
}

#[test]
fn test_source_words_image() {
    let source = Source::Image("/home/pat/image.dmg".into());
    assert_eq!(source.words(), "the disk image /home/pat/image.dmg");
}

#[test]
fn test_source_words_folder() {
    let source = Source::Folder("/home/pat/folder".into());
    assert_eq!(source.words(), "the folder /home/pat/folder");
}

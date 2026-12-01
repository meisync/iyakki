use super::*;

#[test]
fn test_install_item() {
    assert_eq!(INSTALL_ITEM, "ffmpeg-libs");
}

#[test]
fn test_need_parse_video() {
    assert_eq!(Need::parse("video"), Some(Need::Video));
}

#[test]
fn test_need_parse_audio() {
    assert_eq!(Need::parse("audio"), Some(Need::Audio));
}

#[test]
fn test_need_parse_both() {
    assert_eq!(Need::parse("both"), Some(Need::Both));
}

#[test]
fn test_need_parse_invalid() {
    assert_eq!(Need::parse("invalid"), None);
}

#[test]
fn test_need_parse_whitespace() {
    assert_eq!(Need::parse(" video "), Some(Need::Video));
}

#[test]
fn test_bar_text_not_in_image() {
    assert_eq!(bar_text(&Addon::NotInImage), BAR_UNAVAILABLE);
}

#[test]
fn test_bar_text_absent() {
    assert_eq!(bar_text(&Addon::Absent), BAR_NEEDS);
}

#[test]
fn test_bar_text_incomplete() {
    assert_eq!(bar_text(&Addon::Incomplete(vec![])), BAR_NEEDS);
}

#[test]
fn test_bar_text_ready() {
    assert_eq!(bar_text(&Addon::Ready), BAR_BROKEN);
}

#[test]
fn test_data_of_profile_valid() {
    let profile = Path::new("/home/pat/.config/web-profile/user");
    assert_eq!(data_of_profile(profile), Some(Path::new("/home/pat/.config")));
}

#[test]
fn test_data_of_profile_root() {
    let profile = Path::new("/user");
    assert_eq!(data_of_profile(profile), None);
}

#[test]
fn test_settings_text_not_in_image() {
    let (short, long) = settings_text(&Addon::NotInImage);
    assert_eq!(short, "Audio and video add-on: not part of this image");
    assert_eq!(long, "This image has no bridge for H.264 and AAC, so pages that need them cannot play sound or pictures of that kind. Everything else plays.");
}

#[test]
fn test_settings_text_absent() {
    let (short, long) = settings_text(&Addon::Absent);
    assert_eq!(short, "Audio and video add-on: not installed");
    assert_eq!(long, "Pages with H.264 video or AAC sound need it. An administrator installs it in Store, Setup, Browser audio and video, after reading what is inside and its licence. IYAKKI does not ship or host these libraries.");
}

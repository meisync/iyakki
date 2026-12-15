use super::*;

#[test]
fn test_clock_text_less_than_minute() {
    assert_eq!(clock_text(59.0), "0:59");
}

#[test]
fn test_clock_text_exactly_one_minute() {
    assert_eq!(clock_text(60.0), "1:00");
}

#[test]
fn test_clock_text_less_than_hour() {
    assert_eq!(clock_text(3600.0 - 1.0), "59:59");
}

#[test]
fn test_clock_text_exactly_one_hour() {
    assert_eq!(clock_text(3600.0), "1:00:00");
}

#[test]
fn test_clock_text_more_than_one_hour() {
    assert_eq!(clock_text(3661.0), "1:01:01");
}

#[test]
fn test_clock_text_negative_input() {
    assert_eq!(clock_text(-5.0), "0:00");
}

#[test]
fn test_info_line_video_only() {
    let info = Info {
        duration: None,
        video: Some(VideoInfo {
            codec: "h264".to_string(),
            w: 1280,
            h: 720,
            fps: 25.0,
        }),
        audio: None,
    };
    assert_eq!(info.line(), "h264 1280x720 25 fps");
}

#[test]
fn test_info_line_audio_only() {
    let info = Info {
        duration: None,
        video: None,
        audio: Some(AudioInfo {
            codec: "aac".to_string(),
            hz: 44100,
            layout: "stereo".to_string(),
        }),
    };
    assert_eq!(info.line(), "aac 44100 Hz stereo");
}

#[test]
fn test_info_line_video_and_audio() {
    let info = Info {
        duration: None,
        video: Some(VideoInfo {
            codec: "h264".to_string(),
            w: 1280,
            h: 720,
            fps: 25.0,
        }),
        audio: Some(AudioInfo {
            codec: "aac".to_string(),
            hz: 44100,
            layout: "stereo".to_string(),
        }),
    };
    assert_eq!(info.line(), "h264 1280x720 25 fps \u{b7} aac 44100 Hz stereo");
}

#[test]
fn test_info_line_with_duration() {
    let info = Info {
        duration: Some(75.5),
        video: None,
        audio: Some(AudioInfo {
            codec: "aac".to_string(),
            hz: 44100,
            layout: "stereo".to_string(),
        }),
    };
    assert_eq!(info.line(), "aac 44100 Hz stereo \u{b7} 1:15");
}

#[test]
fn test_info_line_video_fps_fractional() {
    let info = Info {
        duration: None,
        video: Some(VideoInfo {
            codec: "h264".to_string(),
            w: 1280,
            h: 720,
            fps: 29.97,
        }),
        audio: None,
    };
    assert_eq!(info.line(), "h264 1280x720 29.97 fps");
}

#[test]
fn test_info_line_all_fields() {
    let info = Info {
        duration: Some(3661.0),
        video: Some(VideoInfo {
            codec: "h264".to_string(),
            w: 1920,
            h: 1080,
            fps: 30.0,
        }),
        audio: Some(AudioInfo {
            codec: "aac".to_string(),
            hz: 48000,
            layout: "surround".to_string(),
        }),
    };
    assert_eq!(info.line(), "h264 1920x1080 30 fps \u{b7} aac 48000 Hz surround \u{b7} 1:01:01");
}

#[test]
fn test_info_line_empty() {
    let info = Info {
        duration: None,
        video: None,
        audio: None,
    };
    assert_eq!(info.line(), "");
}

#[test]
fn test_status_default_values() {
    let status = Status {
        position: 0.0,
        duration: None,
        paused: false,
        ended: false,
        error: None,
    };
    assert_eq!(status.position, 0.0);
    assert_eq!(status.duration, None);
    assert_eq!(status.paused, false);
    assert_eq!(status.ended, false);
    assert_eq!(status.error, None);
}

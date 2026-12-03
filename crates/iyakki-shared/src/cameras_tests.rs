use super::*;

#[test]
fn test_spec_can_manage_owner() {
    let who = Who {
        user: "alice".to_string(),
        manage: false,
        usb_ok: false,
        home: PathBuf::from("/home/pat"),
        may_write: Arc::new(|_| true),
    };
    let spec = Spec {
        id: "cam1".to_string(),
        name: "Camera 1".to_string(),
        address: "rtsp://192.0.2.1:554/stream".to_string(),
        user: "bob".to_string(),
        owner: "alice".to_string(),
        allowed: vec![],
        secret: "".to_string(),
    };
    assert!(who.can_manage(&spec));
}

#[test]
fn test_spec_can_manage_admin() {
    let who = Who {
        user: "alice".to_string(),
        manage: true,
        usb_ok: false,
        home: PathBuf::from("/home/pat"),
        may_write: Arc::new(|_| true),
    };
    let spec = Spec {
        id: "cam1".to_string(),
        name: "Camera 1".to_string(),
        address: "rtsp://192.0.2.1:554/stream".to_string(),
        user: "bob".to_string(),
        owner: "charlie".to_string(),
        allowed: vec![],
        secret: "".to_string(),
    };
    assert!(who.can_manage(&spec));
}

#[test]
fn test_spec_cannot_manage_non_owner_non_admin() {
    let who = Who {
        user: "alice".to_string(),
        manage: false,
        usb_ok: false,
        home: PathBuf::from("/home/pat"),
        may_write: Arc::new(|_| true),
    };
    let spec = Spec {
        id: "cam1".to_string(),
        name: "Camera 1".to_string(),
        address: "rtsp://192.0.2.1:554/stream".to_string(),
        user: "bob".to_string(),
        owner: "charlie".to_string(),
        allowed: vec![],
        secret: "".to_string(),
    };
    assert!(!who.can_manage(&spec));
}

#[test]
fn test_picture_jpeg() {
    let data = vec![0xFF, 0xD8, 0xFF, 0xE0];
    let picture = Picture::Jpeg(data.clone());
    match picture {
        Picture::Jpeg(d) => assert_eq!(d, data),
        _ => panic!("Expected JPEG"),
    }
}


#[test]
fn test_feed_err_timeout() {
    let err = FeedErr::Timeout;
    assert_eq!(err, FeedErr::Timeout);
}

#[test]
fn test_feed_err_lost() {
    let err = FeedErr::Lost("camera disconnected".to_string());
    assert_eq!(err, FeedErr::Lost("camera disconnected".to_string()));
}

#[test]
fn test_feed_err_addon() {
    let err = FeedErr::Addon("plugin failed".to_string());
    assert_eq!(err, FeedErr::Addon("plugin failed".to_string()));
}

#[test]
fn test_feed_err_auth() {
    let err = FeedErr::Auth("bad credentials".to_string());
    assert_eq!(err, FeedErr::Auth("bad credentials".to_string()));
}

#[test]
fn test_feed_err_busy() {
    let err = FeedErr::Busy("already in use".to_string());
    assert_eq!(err, FeedErr::Busy("already in use".to_string()));
}

#[test]
fn test_sound_eq() {
    let sound1 = Sound {
        rate: 44100,
        pcm: vec![10, 20, 30],
    };
    let sound2 = Sound {
        rate: 44100,
        pcm: vec![10, 20, 30],
    };
    assert_eq!(sound1, sound2);
}

#[test]
fn test_sound_ne() {
    let sound1 = Sound {
        rate: 44100,
        pcm: vec![10, 20, 30],
    };
    let sound2 = Sound {
        rate: 22050,
        pcm: vec![10, 20, 30],
    };
    assert_ne!(sound1, sound2);
}

#[test]
fn test_usbcam_eq() {
    let cam1 = UsbCam {
        id: "cam1".to_string(),
        name: "Camera 1".to_string(),
        builtin: false,
    };
    let cam2 = UsbCam {
        id: "cam1".to_string(),
        name: "Camera 1".to_string(),
        builtin: false,
    };
    assert_eq!(cam1, cam2);
}

#[test]
fn test_nousb_list() {
    let no_usb = NoUsb;
    assert_eq!(no_usb.list(), Vec::<UsbCam>::new());
}

#[test]
fn test_nousb_open_failure() {
    let no_usb = NoUsb;
    let result = no_usb.open("cam1");
    assert!(result.is_err());
    match result {
        Err(FeedErr::Lost(msg)) => assert_eq!(msg, "no USB camera"),
        _ => panic!("Expected FeedErr::Lost"),
    }
}

//! Tests of the per-folder Share switch (F-SDK-2466): nothing starts before a yes, the card names the protocol and the address, FTP is off by
//! default and plain FTP only read only on the local network (or as FTPS), DLNA is read only, a path with dots is refused, the connected people
//! are listed from the server and cleared when the share stops, and an unplug stops a share. The server is made up (`MemShareServer`).

use super::share::{ask_text, on_unplug, turn_on, MemShareServer, Protocol, ShareSwitch};

fn photos() -> ShareSwitch {
    ShareSwitch::new("usb-1", "Photos", Protocol::Sftp)
}

#[test]
fn a_new_switch_is_off_and_starts_nothing() {
    let sw = photos();
    assert!(!sw.on, "a share is off until the person turns it on");
    let ftp = ShareSwitch::new("usb-1", "Photos", Protocol::FtpPlain);
    assert!(!ftp.on, "FTP is off by default too");
    let mut server = MemShareServer::new("10.0.0.5");
    assert_eq!(server.started(), 0, "creating a switch starts no server");
    let _ = &mut server;
}

#[test]
fn a_share_turns_on_only_after_the_person_says_yes() {
    let mut sw = photos();
    let mut server = MemShareServer::new("10.0.0.5");
    assert!(turn_on(&mut sw, &mut server, false).is_err(), "no yes, no share");
    assert_eq!(server.started(), 0);
    turn_on(&mut sw, &mut server, true).expect("the yes turns it on");
    assert!(sw.on && server.started() == 1);
    assert_eq!(sw.address.as_deref(), Some("10.0.0.5:22"), "the address the others connect to is shown");
}

#[test]
fn the_card_names_the_protocol_the_folder_and_the_address_before_the_yes() {
    let server = MemShareServer::new("10.0.0.5");
    let text = ask_text(&photos(), &server).expect("an SFTP share can be asked");
    assert!(text.contains("SFTP") && text.contains("Photos") && text.contains("10.0.0.5:22"), "{text}");
}

#[test]
fn ftp_plain_is_refused_unless_it_is_read_only_on_the_local_network_and_ftps_is_allowed() {
    let server = MemShareServer::new("10.0.0.5");
    let plain = ShareSwitch::new("usb-1", "Photos", Protocol::FtpPlain);
    assert!(ask_text(&plain, &server).is_err(), "plain FTP sends passwords in the clear: refused");
    let mut ro_lan = ShareSwitch::new("usb-1", "Photos", Protocol::FtpPlain);
    ro_lan.read_only = true;
    ro_lan.local_network = true;
    assert!(ask_text(&ro_lan, &server).is_ok(), "plain FTP read only on the local network is offered");
    let mut ro_wan = ShareSwitch::new("usb-1", "Photos", Protocol::FtpPlain);
    ro_wan.read_only = true;
    assert!(ask_text(&ro_wan, &server).is_err(), "not on the local network: refused");
    let ftps = ShareSwitch::new("usb-1", "Photos", Protocol::Ftps);
    assert!(ask_text(&ftps, &server).is_ok(), "FTPS is offered");
}

#[test]
fn dlna_is_always_read_only_and_the_card_says_so() {
    let server = MemShareServer::new("10.0.0.5");
    let mut dlna = ShareSwitch::new("usb-1", "Videos", Protocol::Dlna);
    dlna.read_only = false;
    let text = ask_text(&dlna, &server).unwrap();
    assert!(text.contains("read only"), "the card says the media server is read only: {text}");
    assert!(dlna.effective_read_only(), "the switch does not allow writing for DLNA");
}

#[test]
fn a_path_with_dots_is_refused_so_a_share_stays_inside_the_folder() {
    let server = MemShareServer::new("10.0.0.5");
    let mut sw = photos();
    sw.path = "Photos/../../etc".into();
    assert!(ask_text(&sw, &server).is_err(), "a path that climbs out is refused");
}

#[test]
fn the_people_connected_are_listed_and_stopping_clears_them() {
    let mut sw = photos();
    let mut server = MemShareServer::new("10.0.0.5");
    turn_on(&mut sw, &mut server, true).unwrap();
    server.connect("amy");
    server.connect("bob");
    assert_eq!(sw.connected(&server), vec!["amy".to_string(), "bob".to_string()]);
    sw.stop(&mut server);
    assert!(!sw.on && server.started() == 0, "stop stops the server");
    assert!(sw.connected(&server).is_empty(), "nobody is listed after a stop");
}

#[test]
fn an_unplug_stops_the_share_and_says_so() {
    let mut sw = photos();
    let mut server = MemShareServer::new("10.0.0.5");
    turn_on(&mut sw, &mut server, true).unwrap();
    let said = on_unplug(&mut sw, &mut server);
    assert!(!sw.on && server.started() == 0, "the share is stopped with the drive");
    assert!(said.contains("Photos") && said.contains("stopped"), "{said}");
    let mut quiet = photos();
    assert!(on_unplug(&mut quiet, &mut server).is_empty(), "a share that was off says nothing");
}

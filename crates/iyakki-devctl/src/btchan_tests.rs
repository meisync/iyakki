use super::*;
use crate::btfake::{pipe_pair, scripted, FakeTransport};
use crate::phonewire::{Channel as WireChannel, HfpClient, MapClient};
use std::time::Duration;

fn hex(s: &str) -> Vec<u8> {
    let c: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    c.chunks(2).map(|p| u8::from_str_radix(&p.iter().collect::<String>(), 16).unwrap()).collect()
}

const WAIT: Duration = Duration::from_secs(1);

#[test]
fn a_pair_of_pipes_carries_bytes_both_ways_and_reports_timeout_and_close() {
    let (mut a, mut b) = pipe_pair();
    use crate::bthid::{Channel, Recv};
    a.send(b"hello").unwrap();
    assert_eq!(b.recv(WAIT).unwrap(), Recv::Data(b"hello".to_vec()));
    assert_eq!(b.recv(WAIT).unwrap(), Recv::Timeout);
    b.send(b"back").unwrap();
    assert_eq!(a.recv(WAIT).unwrap(), Recv::Data(b"back".to_vec()));
    drop(b);
    assert_eq!(a.recv(WAIT).unwrap(), Recv::Closed);
    assert!(a.send(b"x").is_err());
}

#[test]
fn an_obex_packet_that_arrives_in_pieces_is_read_as_one_packet() {
    // a Connect answer split in three reads, as a stream socket may give it
    let mut ch = ObexChannel::new(Box::new(scripted(|_| vec![hex("a0 00"), hex("0c 10 00 20"), hex("00 cb 00 00 00 05")])), WAIT);
    ch.send(b"x").unwrap();
    assert_eq!(ch.recv().unwrap(), hex("a0 000c 10 00 2000 cb 00000005"));
}

#[test]
fn two_obex_packets_in_one_read_are_given_one_at_a_time() {
    let mut ch = ObexChannel::new(Box::new(scripted(|_| vec![hex("a0 0003 a0 0003")])), WAIT);
    ch.send(b"x").unwrap();
    assert_eq!(ch.recv().unwrap(), hex("a00003"));
    assert_eq!(ch.recv().unwrap(), hex("a00003"));
}

#[test]
fn an_obex_packet_claiming_to_be_huge_or_too_short_is_refused() {
    let mut ch = ObexChannel::new(Box::new(scripted(|_| vec![hex("a0 0001")])), WAIT);
    ch.send(b"x").unwrap();
    assert!(ch.recv().unwrap_err().contains("not an OBEX packet"));
    let mut ch = ObexChannel::new(Box::new(scripted(|_| vec![hex("a0 ffff")])), WAIT);
    ch.send(b"x").unwrap();
    // 65535 bytes announced is allowed by the format, but nothing follows: the phone went silent
    assert!(ch.recv().unwrap_err().contains("did not answer"));
}

#[test]
fn a_silent_or_closed_channel_is_one_plain_sentence() {
    let mut ch = ObexChannel::new(Box::new(scripted(|_| vec![])), WAIT);
    ch.send(b"x").unwrap();
    assert_eq!(ch.recv().unwrap_err(), "the phone did not answer in time");
    let mut p = scripted(|_| vec![]);
    p.close();
    let mut ch = ObexChannel::new(Box::new(p), WAIT);
    assert_eq!(ch.recv().unwrap_err(), "the Bluetooth channel to the phone was closed");
    assert!(ch.send(b"x").unwrap_err().contains("closed"));
}

#[test]
fn the_map_connect_goes_over_the_framed_channel_byte_for_byte() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
    let s2 = seen.clone();
    let p = scripted(move |req: &[u8]| {
        s2.lock().unwrap().push(req.to_vec());
        vec![hex("a0 00"), hex("0c 10 00 20"), hex("00 cb 00 00 00 05")]
    });
    let mut m = MapClient::new(ObexChannel::new(Box::new(p), WAIT));
    m.connect().unwrap();
    // OBEX Connect: 80, length 001a, version 10, flags 00, max packet 2000, Target header 46 0013 + the MAP MAS UUID bb582b40-420c-11db-b0de-0800200c9a66
    assert_eq!(seen.lock().unwrap()[0], hex("80 001a 10 00 2000 46 0013 bb582b40420c11dbb0de0800200c9a66"));
}

#[test]
fn at_lines_are_given_as_they_arrive() {
    let mut ch = AtChannel::new(Box::new(scripted(|req: &[u8]| if req == b"AT+CLCC\r" { vec![b"+CLCC: 1,1,4,0,0,\"+4915".to_vec(), b"1\",145\r\nOK\r\n".to_vec()] } else { vec![] })), WAIT);
    ch.send(b"AT+CLCC\r").unwrap();
    assert_eq!(ch.recv().unwrap(), b"+CLCC: 1,1,4,0,0,\"+4915".to_vec());
    assert_eq!(ch.recv().unwrap(), b"1\",145\r\nOK\r\n".to_vec());
    assert_eq!(ch.recv().unwrap_err(), "the phone did not answer in time");
}

#[test]
fn the_hfp_service_level_connection_runs_the_full_spec_sequence_byte_for_byte() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Vec<u8>>::new()));
    let s2 = seen.clone();
    let p = scripted(move |req: &[u8]| {
        s2.lock().unwrap().push(req.to_vec());
        match req {
            b"AT+BRSF=52\r" => vec![b"\r\n+BRSF: 871\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND=?\r" => vec![b"\r\n+CIND: (\"service\",(0,1)),(\"call\",(0,1)),(\"callsetup\",(0-3)),(\"callheld\",(0-2)),(\"signal\",(0-5)),(\"roam\",(0,1)),(\"battchg\",(0-5))\r\n\r\nOK\r\n".to_vec()],
            b"AT+CIND?\r" => vec![b"\r\n+CIND: 1,0,0,0,4,0,5\r\n\r\nOK\r\n".to_vec()],
            b"AT+CMER=3,0,0,1\r" | b"AT+CLIP=1\r" => vec![b"\r\nOK\r\n".to_vec()],
            _ => vec![b"\r\nERROR\r\n".to_vec()],
        }
    });
    let mut h = HfpClient::new(AtChannel::new(Box::new(p), WAIT));
    assert_eq!(h.handshake().unwrap(), 871);
    let sent: Vec<String> = seen.lock().unwrap().iter().map(|b| String::from_utf8_lossy(b).to_string()).collect();
    assert_eq!(sent, vec!["AT+BRSF=52\r", "AT+CIND=?\r", "AT+CIND?\r", "AT+CMER=3,0,0,1\r", "AT+CLIP=1\r"]);
    assert_eq!(h.call_state(), "no call");
    // the phone says a call is set up: indicator 3 (callsetup) goes to 1: incoming
    h.note_indicator(3, 1);
    assert_eq!(h.call_state(), "a call is coming in");
    h.note_indicator(2, 1);
    h.note_indicator(3, 0);
    assert_eq!(h.call_state(), "a call is active");
}

#[test]
fn the_errno_of_a_failed_connect_becomes_one_sentence_for_the_person() {
    assert!(connect_words(libc::ECONNREFUSED, "message access").contains("refused"));
    assert!(connect_words(libc::ECONNREFUSED, "message access").contains("message access"));
    assert!(connect_words(libc::ETIMEDOUT, "calls").contains("did not answer"));
    assert!(connect_words(libc::EHOSTDOWN, "calls").contains("not in range"));
    assert!(connect_words(libc::EACCES, "calls").contains("not paired"));
    assert!(connect_words(libc::EPERM, "calls").contains("not paired"));
    assert!(connect_words(libc::ENODEV, "calls").contains("no Bluetooth"));
    assert!(connect_words(9999, "calls").contains("could not connect"));
}

#[test]
fn the_fake_transport_serves_channels_and_keeps_a_log_of_what_was_opened() {
    let t = FakeTransport::new();
    t.on_sdp(|| Ok(Box::new(scripted(|_| vec![]))));
    t.on_rfcomm(13, || Ok(Box::new(scripted(|_| vec![]))));
    t.fail_rfcomm(11, "the phone refused the connection");
    assert!(t.open_sdp("AA:BB:CC:DD:EE:FF").is_ok());
    assert!(t.open_rfcomm("AA:BB:CC:DD:EE:FF", 13).is_ok());
    assert_eq!(t.open_rfcomm("AA:BB:CC:DD:EE:FF", 11).err().unwrap(), "the phone refused the connection");
    assert_eq!(t.open_rfcomm("AA:BB:CC:DD:EE:FF", 5).err().unwrap(), "the phone has no channel 5");
    assert_eq!(t.opens(), vec!["sdp AA:BB:CC:DD:EE:FF", "rfcomm AA:BB:CC:DD:EE:FF 13", "rfcomm AA:BB:CC:DD:EE:FF 11", "rfcomm AA:BB:CC:DD:EE:FF 5"]);
}

#[test]
fn an_address_is_checked_before_a_socket_is_asked_for() {
    assert!(check_addr("AA:BB:CC:DD:EE:FF").is_ok());
    assert!(check_addr("AA:BB:CC:DD:EE").is_err());
    assert!(check_addr("not an address").is_err());
    assert!(check_addr("AA:BB:CC:DD:EE:GG").is_err());
}

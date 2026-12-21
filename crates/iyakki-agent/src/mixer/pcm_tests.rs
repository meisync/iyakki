use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use iyakki_core_local::pcmdev::{Got, PcmFormat};

use super::*;
use crate::mixer::sink::FakeSink;
use crate::mixer::{EngineCfg, MixClock, Mixer, MixerCfg, SourceKind};

fn got(format: PcmFormat, channels: u32) -> Got {
    Got { format, channels, rate: 48_000, period_frames: 960, buffer_frames: 9600 }
}

/// A device sink over a fake card: `(sink, card, the old path's fake, the output generation, the engine switch)`.
fn device(clock: &MixClock) -> (DeviceSink, FakePcm, FakeSink, Arc<AtomicU64>, Arc<AtomicBool>) {
    let card = FakePcm::new(clock);
    let old = FakeSink::new();
    let (gen, on) = (Arc::new(AtomicU64::new(1)), Arc::new(AtomicBool::new(true)));
    let (g, o) = (gen.clone(), on.clone());
    let sink = DeviceSink::new(Box::new(card.clone()), Box::new(old.clone()), Box::new(move || Some(format!("plughw:0,{}", g.load(Ordering::SeqCst)))), {
        let g = gen.clone();
        Box::new(move || g.load(Ordering::SeqCst))
    }, Box::new(move || o.load(Ordering::SeqCst)));
    (sink, card, old, gen, on)
}

fn cfg() -> MixerCfg {
    MixerCfg { raise_priority: false, realtime: true, idle_ms: 60_000, engine: EngineCfg::default().no_prefill(), ..MixerCfg::default() }
}

#[test]
fn samples_are_laid_out_at_full_scale_in_every_format_and_stereo_is_fanned_or_folded() {
    let pcm = [1000i16, -2000, 300, -400];
    let mut out = Vec::new();
    lay_out(&pcm, 2, &got(PcmFormat::S16, 2), &mut out);
    assert_eq!(out, [1000i16.to_le_bytes(), (-2000i16).to_le_bytes(), 300i16.to_le_bytes(), (-400i16).to_le_bytes()].concat());
    // the Apple codec's S32: the sample in the top bits (full scale stays full scale)
    lay_out(&[i16::MAX, i16::MIN], 2, &got(PcmFormat::S32, 2), &mut out);
    assert_eq!(out, [((i16::MAX as i32) << 16).to_le_bytes(), ((i16::MIN as i32) << 16).to_le_bytes()].concat());
    assert_eq!(i32::from_le_bytes([out[4], out[5], out[6], out[7]]), i32::MIN, "full scale negative is full scale in 32 bits");
    // S24 in a 32-bit word: full scale in the low 24 bits, the sign carried up (not 48 dB down, not 48 dB up)
    lay_out(&[i16::MIN, 256], 2, &got(PcmFormat::S24In32, 2), &mut out);
    assert_eq!(i32::from_le_bytes([out[0], out[1], out[2], out[3]]), -(1 << 23));
    assert_eq!(i32::from_le_bytes([out[4], out[5], out[6], out[7]]), 256 << 8);
    lay_out(&[-2, 1], 2, &got(PcmFormat::S24Packed, 2), &mut out);
    assert_eq!(out, [0x00, 0xFE, 0xFF, 0x00, 0x01, 0x00]);
    // a T2 Mac's four channels: left on the even ones, right on the odd ones
    lay_out(&[7, -9], 2, &got(PcmFormat::S16, 4), &mut out);
    assert_eq!(out, [7i16.to_le_bytes(), (-9i16).to_le_bytes(), 7i16.to_le_bytes(), (-9i16).to_le_bytes()].concat());
    // a mono card: the fold of both
    lay_out(&[100, 300], 2, &got(PcmFormat::S16, 1), &mut out);
    assert_eq!(out, 200i16.to_le_bytes());
    // the buffer is reused: a second period of the same size does not allocate
    let cap = {
        lay_out(&[0i16; 1920], 2, &got(PcmFormat::S32, 2), &mut out);
        out.capacity()
    };
    lay_out(&[1i16; 1920], 2, &got(PcmFormat::S32, 2), &mut out);
    assert_eq!(out.capacity(), cap);
}

/// The stage that ends the pacing loop: ten seconds of radio through the built-in player. The mix thread goes round its loop once per
/// period, every round ends in ONE blocking write to the card, it never sleeps on its own clock model, and the card (not a timer) paced it.
#[test]
fn ten_seconds_of_playback_are_500_blocking_writes_and_no_pacing_sleep() {
    let clock = MixClock::manual();
    let (sink, card, old, _gen, _on) = device(&clock);
    let m = Mixer::start_with_clock(cfg(), Box::new(sink), clock);
    m.settle();
    let w = m.open_source(SourceKind::Radio, 48_000, 2).unwrap();
    // the station is always half a second ahead (its decoder is paced by the ring), one period more for each period played
    let period = vec![5000i16; 960 * 2];
    for _ in 0..25 {
        assert_eq!(w.write_i16(&period), period.len());
    }
    m.settle();
    for _ in 0..500 {
        assert_eq!(w.write_i16(&period), period.len());
        m.advance(Duration::from_millis(20));
    }
    let st = m.stats();
    let (writes, waits, opens) = {
        let c = card.lock();
        (c.writes, c.waits, c.opens)
    };
    assert_eq!(opens, 1, "the device is opened once and kept");
    assert_eq!(old.lock().open_attempts, 0, "aplay was never asked");
    assert_eq!(st.pacing_sleeps, 0, "the mix thread slept on its clock model although the device paces it: {st:?}");
    assert!((500..=500 + BUFFER_PERIODS as u64 + 2).contains(&writes), "{writes} writes in ten seconds");
    // the period the thread holds right now is either on the card and not yet counted, or counted and not yet on the card
    assert!(st.periods.abs_diff(writes) <= 1, "every mixed period is one write: {} periods, {writes} writes", st.periods);
    assert!(st.loops <= writes + 4, "{} wake-ups for {writes} periods", st.loops);
    assert!(waits >= 480, "the card paced the writer ({waits} writes waited for room)");
    assert_eq!(st.sink_late, 0);
    assert_eq!(st.sink, "the built-in player");
    assert!(st.sink_detail.contains("kernel device hw:0,1 S16_LE 2 ch, buffer 200 ms, period 20 ms"), "{}", st.sink_detail);
    // what the card got is the station, unbroken, from its first sample on
    let heard = card.samples();
    let first = heard.iter().position(|s| *s != 0).expect("sound");
    assert!(heard[first + 2000..heard.len() - 2000].iter().all(|s| (*s - 5000).abs() <= 2), "a gap or a wrong level in what the card got");
    m.shutdown();
}

/// Radio and a notification together, the volume and mute of Settings -> Sound (the master gain: the software volume plugin is not in
/// the path of the built-in player).
#[test]
fn two_sources_sound_together_and_the_master_gain_is_volume_and_mute() {
    let clock = MixClock::manual();
    let (sink, card, _old, _gen, _on) = device(&clock);
    let m = Mixer::start_with_clock(cfg(), Box::new(sink), clock);
    m.settle();
    let radio = m.open_source(SourceKind::Radio, 48_000, 2).unwrap();
    let period = |v: i16| vec![v; 960 * 2];
    let step = |m: &Mixer, n: usize, radio_v: i16| {
        for _ in 0..n {
            radio.write_i16(&period(radio_v));
            m.advance(Duration::from_millis(20));
        }
    };
    for _ in 0..12 {
        radio.write_i16(&period(8000));
    }
    m.settle();
    step(&m, 50, 8000);
    let alone = card.samples().len();
    assert!(card.samples()[alone - 4000..].iter().all(|s| (*s - 8000).abs() <= 2), "the radio alone at its own level");
    // a notification on top (a second of it): both are in what the card gets
    let cue = m.open_source(SourceKind::Notification, 48_000, 2).unwrap();
    cue.write_i16(&vec![4000i16; 960 * 2 * 25]);
    step(&m, 25, 8000);
    let both = card.samples();
    let overlap = &both[alone + 30_000..alone + 40_000];
    assert!(overlap.iter().all(|s| *s >= 4000 + 8000 / 8), "the radio is still there under the cue (ducked, not cut): {:?}", &overlap[..4]);
    assert!(overlap.iter().all(|s| (*s - 8000).abs() > 100), "the cue is in the mix: {:?}", &overlap[..4]);
    cue.finish();
    step(&m, 60, 8000);
    // volume 50 %: half; mute: digital silence; back: the level returns
    m.set_master(0.5);
    step(&m, 20, 8000);
    let s = card.samples();
    assert!(s[s.len() - 4000..].iter().all(|v| (*v - 4000).abs() <= 2), "half volume: {:?}", &s[s.len() - 4..]);
    m.set_master(0.0);
    step(&m, 20, 8000);
    let s = card.samples();
    assert!(s[s.len() - 4000..].iter().all(|v| *v == 0), "muted");
    m.set_master(1.0);
    step(&m, 20, 8000);
    let s = card.samples();
    assert!(s[s.len() - 4000..].iter().all(|v| (*v - 8000).abs() <= 2));
    assert_eq!(card.lock().opens, 1);
    m.shutdown();
}

#[test]
fn an_underrun_is_counted_prepared_and_played_through() {
    let clock = MixClock::manual();
    let (mut sink, card, _old, _gen, _on) = device(&clock);
    sink.open(48_000, 2).unwrap();
    assert!(sink.paces());
    sink.write(&[100i16; 1920]).unwrap();
    card.lock().underrun_next = true;
    sink.write(&[200i16; 1920]).unwrap();
    sink.write(&[300i16; 1920]).unwrap();
    let prepares = card.lock().prepares;
    assert_eq!((sink.xruns(), prepares), (1, 1));
    let s = card.samples();
    assert_eq!((s[0], s[1920], s[3840], s.len()), (100, 200, 300, 5760), "the period that met the underrun was played, once");
    assert!(sink.detail().ends_with("1 underrun(s)"), "{}", sink.detail());
    sink.close();
    let (drains, drops) = {
        let c = card.lock();
        (c.drains, c.drops)
    };
    assert_eq!((drains, drops), (1, 0), "closing plays out what the card holds");
    assert!(!sink.is_open() && !sink.paces());
}

#[test]
fn a_new_output_or_a_flip_of_the_switch_makes_the_sink_stale_and_the_next_open_follows() {
    let clock = MixClock::manual();
    let (mut sink, card, old, gen, on) = device(&clock);
    sink.open(48_000, 2).unwrap();
    assert!(!sink.stale());
    gen.store(3, Ordering::SeqCst); // a monitor was plugged in: the chosen output is device 3 now
    assert!(sink.stale(), "the mixer closes and reopens a stale sink; the sources keep their rings");
    sink.close();
    sink.open(48_000, 2).unwrap();
    assert_eq!(card.lock().open_names, vec![(0, 1), (0, 3)]);
    assert!(!sink.stale());
    // Settings -> Sound: Player aplay (old)
    on.store(false, Ordering::SeqCst);
    assert!(sink.stale());
    sink.abort();
    assert_eq!(card.lock().drops, 1, "aborting throws away what the card holds");
    sink.open(48_000, 2).unwrap();
    assert!(!sink.paces(), "the old path does not pace: the mixer keeps its lead by the clock");
    sink.write(&[5i16; 1920]).unwrap();
    let (opens, len) = {
        let l = old.lock();
        (l.opens, l.samples.len())
    };
    assert_eq!((opens, len), (1, 1920));
    assert_eq!(card.lock().opens, 2, "the device was not opened for the old path");
    assert_eq!(sink.fallback_reason(), None, "chosen, not a failure");
    // and back
    on.store(true, Ordering::SeqCst);
    assert!(sink.stale());
    sink.close();
    sink.open(48_000, 2).unwrap();
    assert!(sink.paces());
    assert_eq!(old.lock().closes, 1);
}

#[test]
fn a_device_that_cannot_be_opened_falls_back_to_the_old_path_and_says_why() {
    let clock = MixClock::manual();
    let (mut sink, card, old, _gen, _on) = device(&clock);
    card.lock().fail_open = Some("cannot open the sound device 0,1: Device or resource busy".into());
    sink.open(48_000, 2).unwrap();
    assert!(!sink.paces());
    assert_eq!(sink.name(), "fake");
    assert_eq!(sink.fallback_reason(), Some("cannot open the sound device 0,1: Device or resource busy"));
    assert!(sink.detail().contains("built-in player not used: cannot open the sound device 0,1"), "{}", sink.detail());
    sink.write(&[9i16; 1920]).unwrap();
    assert_eq!(old.lock().samples.len(), 1920);
    sink.close();
    // an output that is not a kernel card (a Bluetooth sink, a sound server) is the old path's too
    let other = FakePcm::new(&clock);
    let old2 = FakeSink::new();
    let mut s2 = DeviceSink::new(Box::new(other.clone()), Box::new(old2.clone()), Box::new(|| Some("bluealsa".to_string())), Box::new(|| 1), Box::new(|| true));
    s2.open(48_000, 2).unwrap();
    assert_eq!(other.lock().open_names.len(), 0, "nothing was opened by number");
    assert_eq!(s2.fallback_reason(), Some("the output bluealsa is not a sound card of this machine"));
    // both fail: the error is the old path's, and the mixer asks again later as before
    old2.lock().fail_open = Some("aplay ended".into());
    s2.close();
    assert_eq!(s2.open(48_000, 2), Err("aplay ended".to_string()));
}

#[test]
fn the_apple_codec_gets_s32_and_a_t2_mac_gets_four_channels_at_its_own_period() {
    let clock = MixClock::manual();
    // MacBookPro14,1 (CS8409): S24_LE and S32_LE offered; the quiet S24 is never picked
    let apple = FakePcm::new(&clock).offering(&[PcmFormat::S24In32, PcmFormat::S32], (2, 2));
    let mut s = DeviceSink::new(Box::new(apple.clone()), Box::new(FakeSink::new()), Box::new(|| Some("plughw:0,0".to_string())), Box::new(|| 1), Box::new(|| true));
    s.open(48_000, 2).unwrap();
    s.write(&[12345i16, -12345]).unwrap();
    assert_eq!(apple.lock().got.unwrap().format, PcmFormat::S32);
    assert_eq!(apple.lock().bytes, [(12345i32 << 16).to_le_bytes(), (-12345i32 << 16).to_le_bytes()].concat());
    assert_eq!(apple.samples(), vec![12345, -12345]);
    // a T2 Mac: four channels only, S24 in 32 bits only, periods of its own
    let t2 = FakePcm::new(&clock).offering(&[PcmFormat::S24In32], (4, 4));
    t2.lock().own_period = Some(1024);
    let mut s = DeviceSink::new(Box::new(t2.clone()), Box::new(FakeSink::new()), Box::new(|| Some("plughw:1,0".to_string())), Box::new(|| 1), Box::new(|| true));
    s.open(48_000, 2).unwrap();
    s.write(&[100i16, -100]).unwrap();
    let g = t2.lock().got.unwrap();
    assert_eq!((g.format, g.channels, g.period_frames), (PcmFormat::S24In32, 4, 1024));
    assert_eq!(t2.samples(), vec![100, -100, 100, -100]);
    assert!(s.detail().contains("S24_LE 4 ch"), "{}", s.detail());
    // a card that takes none of the formats: the old path
    let odd = FakePcm::new(&clock).offering(&[], (2, 2));
    let old = FakeSink::new();
    let mut s = DeviceSink::new(Box::new(odd), Box::new(old.clone()), Box::new(|| Some("plughw:0,0".to_string())), Box::new(|| 1), Box::new(|| true));
    s.open(48_000, 2).unwrap();
    assert_eq!(old.lock().opens, 1);
}

#[test]
fn the_engine_switch_reads_its_words_and_is_off_until_chosen() {
    for (word, want) in [("builtin", Some(true)), ("Built-in", Some(true)), (" new ", Some(true)), ("aplay", Some(false)), ("old", Some(false)), ("off", Some(false)), ("", None), ("loud", None)] {
        assert_eq!(engine_word(word), want, "{word}");
    }
    assert!(!EngineStatus::default().built_in, "off until chosen");
}

/// A measurement, not a check (run by hand: `-- --ignored --nocapture playback_cpu`): the built-in player on the real clock for
/// `IYAKKI_AUDIO_MEASURE_SECS` (60) seconds with a fake card that plays at the wall clock's pace, a 44.1 kHz stereo "station" (so the
/// resampler runs), and the level tap with its analyser. Prints the CPU of the mix thread, of the feeding thread (the decoder's place) and of the
/// whole process, each in percent of one core. No device is opened.
#[test]
#[ignore]
fn playback_cpu_of_the_built_in_player_with_a_fake_card() {
    let _rt = crate::mixer::rt_serial();
    let secs: u64 = std::env::var("IYAKKI_AUDIO_MEASURE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let clock = MixClock::real();
    let (sink, card, _old, _gen, _on) = device(&clock);
    let m = Mixer::start_with_clock(MixerCfg { raise_priority: false, ..MixerCfg::default() }, Box::new(sink), clock);
    let w = m.open_source(SourceKind::Radio, 44_100, 2).unwrap();
    let tap = crate::leveltap::LevelTap::new();
    tap.activate();
    // one MP3 frame of a 440 Hz tone, as the radio hands it over: 1152 frames
    let frame: Vec<i16> = (0..1152).flat_map(|i| {
        let v = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin() * 9000.0) as i16;
        [v, v]
    }).collect();
    let cpu = || {
        // SAFETY: reads this process's own resource usage into a zeroed struct.
        let ru = unsafe {
            let mut ru: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut ru);
            ru
        };
        (ru.ru_utime.tv_sec as f64 + ru.ru_stime.tv_sec as f64) + (ru.ru_utime.tv_usec as f64 + ru.ru_stime.tv_usec as f64) / 1e6
    };
    let (t0, c0) = (std::time::Instant::now(), cpu());
    let frames = secs * 44_100 / 1152;
    let mut feed_busy = Duration::ZERO;
    for _ in 0..frames {
        let t = std::time::Instant::now();
        tap.push(&frame, 2, 44_100);
        feed_busy += t.elapsed();
        // blocks while the ring is full: the speaker paces the "decoder"
        w.write_i16_wait(&frame, Duration::from_secs(30)).unwrap();
    }
    let (wall, used) = (t0.elapsed().as_secs_f64(), cpu() - c0);
    let st = m.stats();
    let (pushes, looks, _) = tap.counters();
    println!("AUDIO-MEASURE seconds {wall:.1}");
    println!("AUDIO-MEASURE mix thread: {:.2}% of a core (mixing itself {:.2}%), {} periods, {} wake-ups, {} pacing sleeps, {} underruns of the card, {} source underruns", st.thread_cpu_percent, st.cpu_percent, st.periods, st.loops, st.pacing_sleeps, st.sink_late, st.underruns);
    println!("AUDIO-MEASURE level tap: {pushes} pushes took {:.3}% of a core on the feeding thread, {looks} looks by the analyser", feed_busy.as_secs_f64() / wall * 100.0);
    println!("AUDIO-MEASURE whole process (mix + feed + analyser + test harness): {:.2}% of a core", used / wall * 100.0);
    let (writes, waits) = {
        let c = card.lock();
        (c.writes, c.waits)
    };
    println!("AUDIO-MEASURE card: {writes} writes, {waits} waited for room");
    assert_eq!(st.pacing_sleeps, 0);
    m.shutdown();
}

/// A measurement (run by hand): what the radio's play thread paid for the bars per second of 44.1 kHz stereo MP3 before (28 filters with a
/// `cos()` per sample and a buffer per frame, on the play thread) and what it pays now (the copy into the tap), and what the analyser pays on
/// its own thread (25 looks).
#[test]
#[ignore]
fn bars_cost_per_second_before_and_after() {
    let frame: Vec<i16> = (0..1152).flat_map(|i| {
        let v = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / 44_100.0).sin() * 9000.0) as i16;
        [v, v]
    }).collect();
    let rounds = 38 * 20; // twenty seconds of frames
    let t = std::time::Instant::now();
    let mut acc = 0.0f32;
    for _ in 0..rounds {
        acc += crate::radio::band_levels(&frame, 2, 44_100)[5];
    }
    let old = t.elapsed().as_secs_f64() / 20.0;
    let tap = crate::leveltap::LevelTap::new();
    let t = std::time::Instant::now();
    for _ in 0..rounds {
        tap.push(&frame, 2, 44_100);
    }
    let push = t.elapsed().as_secs_f64() / 20.0;
    let mut an = crate::leveltap::Analyser::new();
    let t = std::time::Instant::now();
    for _ in 0..25 * 20 {
        tap.push(&frame, 2, 44_100);
        an.step(&tap);
    }
    let look = t.elapsed().as_secs_f64() / 20.0 - push * 25.0 / 38.0;
    println!("AUDIO-MEASURE bars before: {:.3}% of a core on the play thread ({acc:.1})", old * 100.0);
    println!("AUDIO-MEASURE bars now: {:.4}% of a core on the play thread, {:.3}% on the analyser thread", push * 100.0, look * 100.0);
}

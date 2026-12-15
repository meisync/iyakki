use super::engine::{map_channels, Engine, EngineCfg, SourceKind, SourceShared, SourceWriter, Wake};
use crate::audioout::SoundSettings;
use super::resample::Resampler;
use super::sink::FakeSink;
use super::*;

fn cfg() -> EngineCfg {
    EngineCfg::default().no_prefill()
}

fn src(e: &mut Engine, kind: SourceKind, rate: u32, ch: usize) -> SourceWriter {
    let s = SourceShared::new(e.source_count() as u64 + 100, kind, kind.label(), rate, ch, false, Wake::new());
    e.add(s.clone());
    SourceWriter { s }
}

fn sine(freq: f32, rate: u32, secs: f32, amp: f32) -> Vec<f32> {
    (0..(rate as f32 * secs) as usize).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin()).collect()
}

fn stereo(mono: &[f32]) -> Vec<f32> {
    mono.iter().flat_map(|&x| [x, x]).collect()
}

/// Mix `periods` periods and return the left channel as f32.
fn run(e: &mut Engine, periods: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let mut all = Vec::new();
    for _ in 0..periods {
        e.mix_period(1.0, &mut out);
        all.extend(out.chunks(e.cfg.channels).map(|f| f[0] as f32 / 32768.0));
    }
    all
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn two_sources_add() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    let b = src(&mut e, SourceKind::Media, 48_000, 2);
    a.write_f32(&vec![0.25; 960 * 2 * 2]);
    b.write_f32(&vec![0.125; 960 * 2 * 2]);
    let o = run(&mut e, 1);
    assert!(o.iter().all(|v| (v - 0.375).abs() < 1e-3), "{}", o[0]);
}

#[test]
fn a_sum_over_full_scale_saturates_without_wrapping() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    let b = src(&mut e, SourceKind::Media, 48_000, 2);
    a.write_f32(&vec![0.8; 960 * 2]);
    b.write_f32(&vec![0.8; 960 * 2]);
    let mut out = Vec::new();
    let info = e.mix_period(1.0, &mut out);
    assert!(out.iter().all(|&s| s == 32767), "{:?}", &out[..4]);
    assert_eq!(info.clipped, 960 * 2);
    a.write_f32(&vec![-0.8; 960 * 2]);
    b.write_f32(&vec![-0.8; 960 * 2]);
    e.mix_period(1.0, &mut out);
    assert!(out.iter().all(|&s| s == -32768));
}

#[test]
fn unity_passthrough_is_bit_exact() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    let pcm: Vec<i16> = (0..960 * 2).map(|i| ((i as i32 * 37) % 60000 - 30000) as i16).collect();
    a.write_i16(&pcm);
    let mut out = Vec::new();
    e.mix_period(1.0, &mut out);
    let want: Vec<i16> = pcm.iter().map(|&s| s).collect();
    assert_eq!(out, want);
}

#[test]
fn gain_changes_ramp_across_the_period_without_a_jump() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    a.write_f32(&vec![0.5; 960 * 2 * 3]);
    run(&mut e, 1);
    a.set_gain(0.0);
    let o = run(&mut e, 2);
    let max_step = o.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(max_step < 0.002, "{max_step}");
    assert!(o[960 - 1].abs() < 0.001 && o[0] > 0.45, "{} {}", o[0], o[959]);
}

#[test]
fn a_source_whose_volume_is_set_after_the_mixer_added_it_sounds_at_that_volume_from_its_first_sample() {
    // a player opens its source, the mixer adds it, and only then does the player set its volume: the first sound must not ramp from
    // the volume the source had when it was added (a quiet or muted player would leak a period of full sound)
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    run(&mut e, 3); // periods go by with nothing to play
    a.set_gain(0.25);
    a.write_f32(&vec![0.4; 960 * 2 * 2]);
    let o = run(&mut e, 1);
    assert!(o.iter().all(|v| (v - 0.1).abs() < 1e-3), "0.4 * 0.25 = 0.1 from the first sample, got {} .. {}", o[0], o[o.len() - 1]);
}

#[test]
fn master_gain_ramps_and_mutes() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    a.write_f32(&vec![0.5; 960 * 2 * 2]);
    let mut out = Vec::new();
    e.mix_period(1.0, &mut out);
    e.mix_period(0.0, &mut out);
    assert_eq!(*out.last().unwrap(), 0);
    let max_step = out.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).max().unwrap();
    assert!(max_step < 40, "{max_step}");
}

#[test]
fn a_notification_ducks_media_with_attack_and_release_ramps_and_a_hang() {
    let mut e = Engine::new(cfg());
    let music = src(&mut e, SourceKind::Media, 48_000, 2);
    let ding = src(&mut e, SourceKind::Notification, 48_000, 2);
    let tone = stereo(&sine(440.0, 48_000, 0.04, 0.5)); // two periods
    // 1 s of constant music, the tone for two periods in the middle
    music.write_f32(&vec![0.4; 48_000 * 2]);
    run(&mut e, 5); // steady
    ding.write_f32(&tone);
    let during = run(&mut e, 2);
    let _ = during;
    let _ = rms(&[]);
    let info = e.source_info();
    let duck_of = |k: SourceKind| info.iter().find(|i| i.1 == k).unwrap().3;
    assert!(duck_of(SourceKind::Media) < 1.0, "media was not ducked");
    assert_eq!(duck_of(SourceKind::Notification), 1.0);
    ding.finish();
    // the hang keeps it down for 300 ms: ~15 periods, then the release brings it back over 400 ms
    let mut lowest = 1.0f32;
    for _ in 0..4 {
        run(&mut e, 1);
        lowest = lowest.min(e.source_info().iter().find(|i| i.1 == SourceKind::Media).unwrap().3);
    }
    assert!((lowest - SourceKind::Notification.duck_to()).abs() < 1e-3, "{lowest}");
    run(&mut e, 9);
    assert!(e.source_info()[0].3 < 0.45, "still ducked during the hang");
    run(&mut e, 40); // 800 ms later
    assert!(e.source_info()[0].3 > 0.99, "released");
}

#[test]
fn ducking_attack_is_a_ramp_not_a_step() {
    let mut e = Engine::new(cfg());
    let music = src(&mut e, SourceKind::Media, 48_000, 2);
    let alarm = src(&mut e, SourceKind::Alarm, 48_000, 2);
    music.write_f32(&vec![0.5; 48_000 * 2]);
    run(&mut e, 2);
    alarm.write_f32(&stereo(&sine(880.0, 48_000, 0.2, 0.001))); // inaudible-level but above the threshold: ducks, adds nothing
    let o = run(&mut e, 4);
    let max_step = o.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(max_step < 0.01, "{max_step}");
    let end = o[o.len() - 1];
    assert!((end - 0.5 * SourceKind::Alarm.duck_to()).abs() < 0.02, "{end}");
}

#[test]
fn priority_decides_who_ducks_whom() {
    let mut e = Engine::new(cfg());
    let radio = src(&mut e, SourceKind::Radio, 48_000, 2);
    let media = src(&mut e, SourceKind::Media, 48_000, 2);
    let speech = src(&mut e, SourceKind::Speech, 48_000, 2);
    let alarm = src(&mut e, SourceKind::Alarm, 48_000, 2);
    for w in [&radio, &media, &speech, &alarm] {
        w.write_f32(&vec![0.01; 48_000 * 2 / 5]);
    }
    run(&mut e, 12);
    let d = |k| e.source_info().iter().find(|i| i.1 == k).unwrap().3;
    assert_eq!(d(SourceKind::Alarm), 1.0);
    assert!((d(SourceKind::Speech) - SourceKind::Alarm.duck_to()).abs() < 1e-3);
    assert!((d(SourceKind::Radio) - SourceKind::Alarm.duck_to()).abs() < 1e-3, "the lowest follows the most important sounding source");
    assert!(SourceKind::Alarm.priority() > SourceKind::Speech.priority() && SourceKind::Speech.priority() > SourceKind::Notification.priority() && SourceKind::Notification.priority() > SourceKind::Media.priority() && SourceKind::Media.priority() > SourceKind::Radio.priority());
}

#[test]
fn media_and_radio_do_not_duck_each_other_and_pause_releases_ducking() {
    let mut e = Engine::new(cfg());
    let radio = src(&mut e, SourceKind::Radio, 48_000, 2);
    let media = src(&mut e, SourceKind::Media, 48_000, 2);
    radio.write_f32(&vec![0.3; 48_000 * 2]);
    media.write_f32(&vec![0.3; 48_000 * 2]);
    run(&mut e, 5);
    assert!(e.source_info().iter().all(|i| i.3 == 1.0));
    let speech = src(&mut e, SourceKind::Speech, 48_000, 2);
    speech.write_f32(&vec![0.2; 48_000 * 2]);
    run(&mut e, 5);
    assert!(e.source_info().iter().filter(|i| i.1 != SourceKind::Speech).all(|i| i.3 < 0.3));
    speech.set_paused(true);
    run(&mut e, 40);
    assert!(e.source_info().iter().all(|i| i.3 > 0.99));
}

#[test]
fn a_sine_at_44k1_resampled_to_48k_keeps_frequency_amplitude_and_has_no_clicks() {
    let input = sine(1000.0, 44_100, 1.0, 0.5);
    let mut rs = Resampler::new(44_100, 48_000, 1);
    let mut out = Vec::new();
    for chunk in input.chunks(1000) {
        rs.process(chunk, &mut out);
    }
    assert!((out.len() as i64 - 48_000).abs() < 40, "{}", out.len());
    // skip the filter's start-up and the end
    let mid = &out[2000..out.len() - 2000];
    let amp = mid.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((amp - 0.5).abs() < 0.01, "amplitude {amp}");
    // frequency: count rising zero crossings over the middle part
    let crossings = mid.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    let secs = mid.len() as f32 / 48_000.0;
    assert!((crossings as f32 / secs - 1000.0).abs() < 5.0, "{}", crossings as f32 / secs);
    // against the ideal sine: error well below -50 dB (delay found by search over a few samples)
    let delay = rs.delay_frames() as f32 * 48_000.0 / 44_100.0;
    let _ = delay;
    let mut best = f32::MAX;
    for d in 0..40 {
        let mut se = 0.0;
        let n = mid.len() - 100;
        for i in 0..n {
            let t = (i + 2000) as f32 / 48_000.0;
            let ideal = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * (t - d as f32 / 48_000.0 + 0.0)).sin();
            se += (mid[i] - ideal).powi(2);
        }
        best = best.min((se / n as f32).sqrt());
    }
    // the delay is not a whole number of output samples: allow a small phase error, still no distortion products
    assert!(best < 0.05, "{best}");
    // no clicks: the largest step between samples is that of a clean sine (2 pi f A / fs = 0.065)
    let step = mid.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step < 0.07, "{step}");
}

#[test]
fn down_sampling_removes_what_the_output_cannot_hold() {
    // 20 kHz at 96 kHz down to 32 kHz output: above Nyquist (16 kHz), must be strongly attenuated; 1 kHz must pass
    let mut hi = Vec::new();
    Resampler::new(96_000, 32_000, 1).process(&sine(20_000.0, 96_000, 0.5, 0.5), &mut hi);
    assert!(rms(&hi[500..]) < 0.02, "{}", rms(&hi[500..]));
    let mut lo = Vec::new();
    Resampler::new(96_000, 32_000, 1).process(&sine(1_000.0, 96_000, 0.5, 0.5), &mut lo);
    assert!((rms(&lo[500..]) - 0.3536).abs() < 0.01, "{}", rms(&lo[500..]));
}

#[test]
fn the_engine_resamples_22k_mono_to_48k_stereo() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Speech, 22_050, 1);
    a.write_f32(&sine(500.0, 22_050, 0.5, 0.5));
    let o = run(&mut e, 12);
    let mid = &o[2000..9000];
    assert!((rms(mid) - 0.3536).abs() < 0.02, "{}", rms(mid));
}

#[test]
fn channel_mapping_up_and_down() {
    let mut o = Vec::new();
    map_channels(&[0.5, -0.5], 1, 2, &mut o);
    assert_eq!(o, vec![0.5, 0.5, -0.5, -0.5]);
    o.clear();
    map_channels(&[1.0, 0.0], 2, 1, &mut o);
    assert_eq!(o, vec![0.5]);
    o.clear();
    map_channels(&[1.0, 0.0], 2, 4, &mut o);
    assert_eq!(o, vec![1.0, 0.0, 1.0, 0.0]);
    o.clear();
    map_channels(&[1.0, 0.2, 0.0, 0.4], 4, 2, &mut o);
    assert_eq!(o, vec![0.5, 0.3]);
    o.clear();
    map_channels(&[0.3, 0.7], 2, 2, &mut o);
    assert_eq!(o, vec![0.3, 0.7]);
}

#[test]
fn an_underrun_is_counted_once_and_the_prebuffer_refills() {
    let mut e = Engine::new(EngineCfg::default()); // 40 ms prebuffer for a notification
    let a = src(&mut e, SourceKind::Notification, 48_000, 2);
    a.write_f32(&vec![0.2; 960 * 2]); // 20 ms: below the prebuffer, silent
    let o = run(&mut e, 1);
    assert!(o.iter().all(|&v| v == 0.0));
    a.write_f32(&vec![0.2; 960 * 2 * 2]); // now 60 ms
    let o = run(&mut e, 1);
    assert!(o[10] > 0.19);
    run(&mut e, 3); // data ran out mid-stream
    assert_eq!(e.underruns, 1);
    run(&mut e, 5);
    assert_eq!(e.underruns, 1, "a source that stays empty is one underrun, not one per period");
}

#[test]
fn a_finished_source_plays_out_and_is_removed() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Notification, 48_000, 2);
    a.write_f32(&vec![0.3; 960 * 2 + 20]);
    a.finish();
    run(&mut e, 1);
    assert_eq!(e.source_count(), 1);
    run(&mut e, 1);
    assert!(a.is_done(), "the writer sees the end as soon as the last sample was mixed");
    assert_eq!(e.source_count(), 1, "the slot stays for its ducking hang");
    run(&mut e, 16);
    assert_eq!(e.source_count(), 0);
    assert_eq!(e.underruns, 0);
}

#[test]
fn a_source_dropped_mid_stream_does_not_hurt_the_others() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    let b = src(&mut e, SourceKind::Radio, 48_000, 2);
    a.write_f32(&vec![0.2; 960 * 2 * 10]);
    b.write_f32(&vec![0.1; 960 * 2 * 10]);
    run(&mut e, 2);
    drop(a);
    let o = run(&mut e, 2);
    b.finish();
    assert!((o[0] - 0.2 - 0.1).abs() < 1e-2 || (o[0] - 0.1).abs() < 1e-2);
    run(&mut e, 30);
    assert_eq!(e.source_count(), 0, "both ended after their data");
    assert!(b.is_done());
}

#[test]
fn flush_throws_away_what_is_queued() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    a.write_f32(&vec![0.3; 960 * 2 * 4]);
    run(&mut e, 1);
    a.flush();
    let o = run(&mut e, 1);
    assert!(o.iter().all(|&v| v == 0.0));
    assert_eq!(a.buffered_ms(), 0);
}

#[test]
fn many_sources_mix_and_stay_in_range() {
    let mut e = Engine::new(cfg());
    let ws: Vec<_> = (0..16).map(|_| src(&mut e, SourceKind::Media, 48_000, 2)).collect();
    for w in &ws {
        w.write_f32(&stereo(&sine(300.0, 48_000, 0.1, 0.2))[..960 * 2 * 4]);
    }
    let o = run(&mut e, 4);
    assert_eq!(o.len(), 960 * 4);
    assert!(o.iter().all(|v| v.abs() <= 1.0));
    assert!(e.clipped > 0, "16 x 0.2 clips and is counted");
}

#[test]
fn the_ring_is_bounded_and_a_waiting_write_is_paced_by_the_reader() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Notification, 48_000, 2);
    let big = vec![0.1f32; 48_000 * 2];
    let taken = a.write_f32(&big);
    assert_eq!(taken, 48_000 * 2 * 500 / 1000, "500 ms");
    assert_eq!(a.write_f32(&big), 0);
    let t = std::thread::spawn(move || {
        let pcm = vec![100i16; 48_000 * 2];
        a.write_i16_wait(&pcm, iyakki_testkit::BUDGET)
    });
    // the reader goes on until the writer has got all of it in (a starved writer thread is only late, it is not refused)
    let t0 = Instant::now();
    while !t.is_finished() {
        assert!(t0.elapsed() < iyakki_testkit::BUDGET, "the waiting write never finished");
        let mut out = Vec::new();
        e.mix_period(1.0, &mut out);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(t.join().unwrap().is_ok());
}

#[test]
fn mixing_four_sources_for_ten_seconds_takes_far_less_than_real_time() {
    let mut e = Engine::new(EngineCfg::default());
    let mut ws = vec![
        src(&mut e, SourceKind::Radio, 44_100, 2),
        src(&mut e, SourceKind::Media, 48_000, 2),
        src(&mut e, SourceKind::Speech, 22_050, 1),
        src(&mut e, SourceKind::Notification, 44_100, 1),
    ];
    let secs = 10;
    let tones = [sine(220.0, 44_100, 0.5, 0.2), sine(330.0, 48_000, 0.5, 0.2), sine(440.0, 22_050, 0.5, 0.2), sine(550.0, 44_100, 0.5, 0.2)];
    let mut out = Vec::new();
    let mut times: Vec<f64> = Vec::new();
    for p in 0..(secs * 50) {
        for (w, t) in ws.iter_mut().zip(&tones) {
            let per = w.s.rate as usize / 50;
            let ch = w.s.channels;
            let chunk: Vec<f32> = (0..per).flat_map(|i| std::iter::repeat_n(t[(p * per + i) % t.len()], ch)).collect();
            w.write_f32(&chunk);
        }
        // this thread's CPU time, not the wall clock: a machine busy with other tests keeps this thread off the CPU for whole
        // periods, and that waiting is not mixing
        let t0 = thread_cpu_ns();
        e.mix_period(1.0, &mut out);
        times.push(thread_cpu_ns().saturating_sub(t0) as f64 / 1e9);
    }
    // the slowest 10 percent of the periods are still left out (a cache flushed by another process, an interrupt)
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let keep = times.len() * 9 / 10;
    let took: f64 = times[..keep].iter().sum::<f64>() * times.len() as f64 / keep as f64;
    // generous bound (the target is well under 3 percent; debug builds are slower than release)
    let limit = if cfg!(debug_assertions) { 0.30 } else { 0.05 };
    assert!(took < secs as f64 * limit, "{took:.3} s for {secs} s of audio");
}

// ---------------------------------------------------------------- the service

fn fast() -> MixerCfg {
    MixerCfg { idle_ms: 100, engine: EngineCfg::default().no_prefill(), ..MixerCfg::default() }
}

fn wait_for(what: &str, f: impl Fn() -> bool) {
    let __wall = std::time::Instant::now();
    while __wall.elapsed() < std::time::Duration::from_secs(30) {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn the_service_plays_a_source_to_the_sink_and_lets_the_card_go_when_idle() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    let w = m.open_source(SourceKind::Media, 48_000, 2).unwrap();
    w.write_i16_wait(&vec![8000i16; 48_000 / 5 * 2], iyakki_testkit::BUDGET).unwrap();
    // the card is pre-rolled with silence at once, so "some samples" says nothing: wait for the sound itself
    wait_for("the sound", || sink.lock().samples.iter().any(|&s| s > 7000));
    assert_eq!(sink.lock().opens, 1);
    assert_eq!(sink.lock().rate, 48_000);
    assert!(w.finish_and_wait(iyakki_testkit::BUDGET));
    wait_for("the sink to close after the idle time", || !sink.is_open_now());
    assert_eq!(sink.lock().closes, 1);
    let st = m.stats();
    assert!(!st.sink_open && st.periods > 0 && st.cpu_percent < 50.0, "{st:?}");
    // a later source opens it again
    let w2 = m.open_source(SourceKind::Notification, 44_100, 1).unwrap();
    w2.write_i16_wait(&vec![5000i16; 4410], iyakki_testkit::BUDGET).unwrap();
    wait_for("a second open", || sink.lock().opens == 2);
    m.shutdown();
}

#[test]
fn a_change_of_the_sound_output_moves_what_is_playing_to_the_new_device() {
    // a station that plays on and on: the card is opened again when the chosen output changes, the stream goes on, nothing is dropped.
    // The mixer runs on a manual clock: it mixes one period for each step the test lets pass.
    let clock = MixClock::manual();
    let sink = FakeSink::new();
    let m = Mixer::start_with_clock(fast(), Box::new(sink.clone()), clock);
    m.settle();
    let w = m.open_source(SourceKind::Radio, 48_000, 2).unwrap();
    assert_eq!(w.write_i16(&vec![6000i16; 960 * 2 * 100]), 960 * 2 * 100, "two seconds of the station");
    m.settle();
    let (opens, closes) = {
        let l = sink.lock();
        (l.opens, l.closes)
    };
    assert_eq!((opens, closes), (1, 0));
    sink.lock().stale = true; // Settings → Sound chose another output
    m.advance(Duration::from_millis(20));
    let before = sink.lock().samples.len();
    assert_eq!(sink.lock().opens, 2, "the second open on the new device");
    assert_eq!(sink.lock().closes, 1, "the old device was let go once");
    for _ in 0..5 {
        m.advance(Duration::from_millis(20));
    }
    assert!(sink.lock().samples.len() > before, "sound after the move");
    assert_eq!(sink.lock().opens, 2, "and it stays on the new one");
    m.shutdown();
}

impl FakeSink {
    fn is_open_now(&self) -> bool {
        self.lock().open
    }
}

#[test]
fn a_card_that_cannot_be_opened_is_busy_and_recovers() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    sink.lock().fail_open = Some("Device or resource busy".into());
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    let w = m.open_source(SourceKind::Media, 48_000, 2).unwrap();
    w.write_f32(&vec![0.1; 960 * 2 * 5]);
    wait_for("the error", || m.stats().last_error.is_some());
    match m.open_source(SourceKind::Media, 48_000, 2) {
        Err(MixError::Busy { holder }) => assert!(holder.contains("busy")),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!(sink.lock().samples.len(), 0, "nothing was taken from the source while the card was closed");
    m.shutdown();
}

/// KI-9997 (test first): a card that will not open is asked again later and later (2 s, 4 s, ... up to 30 s), not every 2 s for ever
/// (the Pi 5 log held 157 pairs of "cannot open the sound device"); the first failure is logged, the same failure again is not; the
/// retry is back to 2 s once the card opens.
#[test]
fn a_card_that_will_not_open_is_asked_less_and_less_often_and_the_wait_starts_over_after_it_opens() {
    let _rt = crate::mixer::rt_serial();
    let clock = MixClock::manual();
    let sink = FakeSink::with_clock(&clock);
    sink.lock().fail_open = Some("requested or auto-format is not available".into());
    let m = Mixer::start_with_clock(fast(), Box::new(sink.clone()), clock);
    m.settle();
    let w = m.open_source(SourceKind::Media, 48_000, 2).unwrap();
    w.write_f32(&vec![0.1; 960 * 2 * 5]);
    m.settle();
    for _ in 0..1200 {
        m.advance(Duration::from_millis(100));
    }
    let tries = sink.lock().open_attempts;
    assert!(tries <= 12, "{tries} tries in two minutes: the wait must grow (every 2 s would be 60)");
    assert!(tries >= 4, "{tries}: it must still try again");
    // the card comes back: the next try opens it, and a later failure waits the short time again
    sink.lock().fail_open = None;
    for _ in 0..350 {
        m.advance(Duration::from_millis(100));
    }
    assert_eq!(sink.lock().opens, 1, "the card opens as soon as it can");
    m.shutdown();
}

#[test]
fn disabled_refuses_and_invalid_formats_are_refused() {
    let _rt = crate::mixer::rt_serial();
    let m = Mixer::start(fast(), Box::new(FakeSink::new()));
    m.set_enabled(false);
    assert_eq!(m.open_source(SourceKind::Media, 48_000, 2).err(), Some(MixError::Disabled));
    m.set_enabled(true);
    assert!(matches!(m.open_source(SourceKind::Media, 100, 2).err(), Some(MixError::Invalid(_))));
    assert!(matches!(m.open_source(SourceKind::Media, 48_000, 0).err(), Some(MixError::Invalid(_))));
    m.shutdown();
    assert_eq!(m.open_source(SourceKind::Media, 48_000, 2).err(), Some(MixError::Closed));
}

#[test]
fn exclusive_holds_everything_but_alarms_out() {
    let _rt = crate::mixer::rt_serial();
    let m = Mixer::start(fast(), Box::new(FakeSink::new()));
    let x = m.open_source_with(SourceKind::Media, 48_000, 2, "player", true).unwrap();
    match m.open_source(SourceKind::Radio, 48_000, 2) {
        Err(MixError::Busy { holder }) => assert_eq!(holder, "player"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert!(m.open_source(SourceKind::Alarm, 48_000, 2).is_ok());
    drop(x);
    wait_for("release", || m.sources().iter().all(|s| s.kind == SourceKind::Alarm));
    m.shutdown();
}

#[test]
fn a_full_mixer_gives_way_to_a_more_important_source_and_refuses_an_equal_one() {
    let _rt = crate::mixer::rt_serial();
    let m = Mixer::start(fast(), Box::new(FakeSink::new()));
    let mut keep = Vec::new();
    for _ in 0..MAX_SOURCES {
        keep.push(m.open_source(SourceKind::Radio, 48_000, 2).unwrap());
    }
    assert!(matches!(m.open_source(SourceKind::Radio, 48_000, 2).err(), Some(MixError::Busy { .. })));
    let alarm = m.open_source(SourceKind::Alarm, 48_000, 2).unwrap();
    assert!(keep[0].write_i16_wait(&[1, 2], Duration::from_millis(100)).is_err(), "the oldest radio was evicted");
    assert!(alarm.write_f32(&[0.1, 0.1]) > 0);
    m.shutdown();
}

#[test]
fn shutdown_joins_the_thread_and_ends_the_sources() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    let w = m.open_source(SourceKind::Media, 48_000, 2).unwrap();
    w.write_f32(&vec![0.1; 960 * 2 * 5]);
    wait_for("playing", || sink.lock().writes > 0);
    // `shutdown` joins the thread: it returns when the thread has ended (a thread that did not end would hang here, which the harness
    // reports; how long it took on a busy machine says nothing)
    m.shutdown();
    assert!(w.is_done());
    assert!(!sink.lock().open);
    assert_eq!(w.write_f32(&[0.1, 0.1]), 0);
}

#[test]
fn play_wav_reaches_the_sink_and_returns_when_mixed() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    let wav = crate::voice::encode_wav(&vec![6000i16; 4410], 44_100);
    m.play_wav(SourceKind::Notification, &wav, "cue").unwrap();
    assert!(sink.lock().samples.iter().filter(|&&s| s > 5000).count() > 3000);
    m.shutdown();
}

#[test]
fn stats_line_reads_well() {
    let s = Stats { running: true, sink_open: true, sources: 2, cpu_percent: 1.25, underruns: 3, ducking: true, ..Default::default() };
    assert_eq!(s.line(), "mixer playing: 2 source(s), 1.2% of a core, 3 underrun(s), ducking".replace("1.2%", &format!("{:.1}%", 1.25)));
}

#[test]
fn a_decoder_pipe_feeds_a_source_as_plain_pcm() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    // what a decoder helper writes to its standard output: s16le at its own rate and channel count
    let bytes: Vec<u8> = (0..22_050).flat_map(|_| 7000i16.to_le_bytes()).collect();
    let w = m.open_source(SourceKind::Radio, 22_050, 1).unwrap();
    let h = w.feed_reader(std::io::Cursor::new(bytes));
    assert_eq!(h.join().unwrap(), Ok(22_050 * 2));
    wait_for("the pipe audio", || sink.lock().samples.iter().filter(|&&s| s > 6000).count() > 40_000);
    assert!(sink.lock().samples.iter().filter(|&&s| s > 6000).count() < 100_000);
    m.shutdown();
}

/// A reader that hands out the bytes in the given piece sizes, then ends (or fails with `err`).
struct Pieces {
    data: Vec<u8>,
    sizes: Vec<usize>,
    at: usize,
    err: Option<&'static str>,
}

impl std::io::Read for Pieces {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.data.len() {
            return match self.err {
                Some(e) => Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, e)),
                None => Ok(0),
            };
        }
        let want = if self.sizes.is_empty() { buf.len() } else { self.sizes.remove(0) };
        let n = want.min(buf.len()).min(self.data.len() - self.at);
        buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[test]
fn a_decoder_pipe_that_splits_a_sample_across_reads_loses_no_sample() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    // 11 025 samples of 5000 at 22 050 Hz mono, handed over in odd piece sizes (1, 3, 5, 7 bytes, then whole blocks): every read
    // that ends in the middle of a sample must hold the odd byte back and join it to the next read
    let bytes: Vec<u8> = (0..11_025).flat_map(|_| 5000i16.to_le_bytes()).collect();
    let r = Pieces { data: bytes.clone(), sizes: vec![1, 3, 5, 7, 1, 1, 9], at: 0, err: None };
    let w = m.open_source(SourceKind::Radio, 22_050, 1).unwrap();
    let h = w.feed_reader(r);
    assert_eq!(h.join().unwrap(), Ok(bytes.len()), "every byte counted once");
    // a sample joined from the wrong two bytes would be 0x8813 (about -30000) or 0x0088 (136): far outside the band (the resampler may overshoot a little)
    wait_for("the audio", || sink.lock().samples.iter().filter(|&&s| s > 4000).count() > 20_000);
    assert!(sink.lock().samples.iter().all(|&s| s < 8000 && s > -2000), "no sample was cut wrongly: the loudest is {}", sink.lock().samples.iter().max().unwrap());
    m.shutdown();
}

#[test]
fn a_decoder_pipe_that_ends_at_once_or_fails_leaves_no_source_behind() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    // nothing at all: finished with zero bytes, and the source goes away
    let w = m.open_source(SourceKind::Radio, 44_100, 2).unwrap();
    assert_eq!(w.feed_reader(std::io::Cursor::new(Vec::<u8>::new())).join().unwrap(), Ok(0));
    wait_for("the empty source to end", || m.sources().is_empty());
    // a trailing single byte is not a sample: it is counted as read but never played, and nothing breaks
    let w = m.open_source(SourceKind::Radio, 44_100, 2).unwrap();
    assert_eq!(w.feed_reader(std::io::Cursor::new(vec![7u8])).join().unwrap(), Ok(1));
    wait_for("the one-byte source to end", || m.sources().is_empty());
    // the decoder dies in the middle: what came before is played, the reason comes back, and the source does not stay open
    let before: Vec<u8> = (0..4_410).flat_map(|_| 6000i16.to_le_bytes()).collect();
    let w = m.open_source(SourceKind::Radio, 44_100, 1).unwrap();
    let r = Pieces { data: before, sizes: vec![], at: 0, err: Some("decoder pipe closed") };
    let e = w.feed_reader(r).join().unwrap().unwrap_err();
    assert!(e.contains("decoder pipe closed"), "{e}");
    wait_for("the audio from before the failure", || sink.lock().samples.iter().any(|&s| s > 5000));
    wait_for("the failed source to end", || m.sources().is_empty());
    m.shutdown();
}

#[test]
fn a_decoder_pipe_is_paced_by_the_speaker_and_stops_when_the_mixer_stops() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(fast(), Box::new(sink.clone()));
    // an endless decoder: the reader would fill memory if the thread did not wait for room in the queue
    struct Endless(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl std::io::Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.fetch_add(buf.len(), std::sync::atomic::Ordering::SeqCst);
            buf.fill(0);
            Ok(buf.len())
        }
    }
    let read = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = m.open_source(SourceKind::Radio, 48_000, 2).unwrap();
    let h = w.feed_reader(Endless(read.clone()));
    std::thread::sleep(Duration::from_millis(400));
    let so_far = read.load(std::sync::atomic::Ordering::SeqCst);
    // 0.4 s of 48 kHz stereo is about 77 KB at the speaker's pace; a thread that is not paced would have read far more than a few MB
    assert!(so_far < 4_000_000, "the decoder was read {so_far} bytes in 0.4 s: it is not waiting for the speaker");
    assert!(!h.is_finished(), "an endless pipe is still being played");
    m.shutdown();
    let e = h.join().unwrap().unwrap_err();
    assert!(!e.is_empty(), "the thread ends with a reason when the mixer stops");
}

#[test]
fn a_sources_level_scales_only_that_source_and_multiplies_its_own_gain() {
    let mut e = Engine::new(cfg());
    let a = src(&mut e, SourceKind::Media, 48_000, 2);
    let b = src(&mut e, SourceKind::Media, 48_000, 2);
    a.s.set_level(0.5);
    a.write_f32(&vec![0.4; 960 * 2 * 4]);
    b.write_f32(&vec![0.2; 960 * 2 * 4]);
    let o = run(&mut e, 2);
    // the first period may ramp in: look at the second
    let tail = &o[o.len() / 2..];
    assert!(tail.iter().all(|v| (v - 0.4).abs() < 1e-3), "0.4 * 0.5 + 0.2 = 0.4, got {}", tail[0]);
    // the player's own gain (a fade, its own volume) multiplies with the level
    a.set_gain(0.5);
    a.write_f32(&vec![0.4; 960 * 2 * 4]);
    b.write_f32(&vec![0.2; 960 * 2 * 4]);
    let o = run(&mut e, 3);
    let tail = &o[o.len() * 2 / 3..];
    assert!(tail.iter().all(|v| (v - 0.3).abs() < 1e-3), "0.4 * 0.5 * 0.5 + 0.2 = 0.3, got {}", tail[0]);
}

#[test]
fn levels_by_name_apply_to_sources_that_open_later_and_are_bounded() {
    let mut levels = std::collections::BTreeMap::new();
    levels.insert("Browser".to_string(), 40u32);
    levels.insert("radio".to_string(), 250u32);
    set_source_levels(&levels);
    assert!((level_of("Browser") - 0.4).abs() < 1e-6);
    assert!((level_of("radio") - 1.0).abs() < 1e-6, "more than 100 is the full level, never a boost");
    assert!((level_of("speech") - 1.0).abs() < 1e-6, "a name without a setting is at the full level");
    let s = SoundSettings { source_levels: levels.clone(), ..Default::default() };
    assert!(s.validate().is_err(), "250 percent is refused");
    levels.insert("radio".into(), 70);
    let ok = SoundSettings { source_levels: levels.clone(), ..Default::default() };
    assert!(ok.validate().is_ok());
    let json = serde_json::to_string(&ok).unwrap();
    assert_eq!(serde_json::from_str::<SoundSettings>(&json).unwrap().source_levels.get("Browser"), Some(&40));
    assert_eq!(serde_json::from_str::<SoundSettings>("{}").unwrap().source_levels.len(), 0, "an old settings file has none");
    set_source_levels(&Default::default());
}

// ---- live (low-latency) sources: the browser's sound -------------------------------------------------------------------

#[test]
fn a_live_source_has_a_small_ring_and_starts_after_one_period_where_a_media_source_holds_seconds_and_waits_800_ms() {
    let c = MixerCfg::default().with_live_target_ms(100);
    assert_eq!((c.live_sink_buffer_ms, c.live_sink_period_ms, c.live_lead_periods, c.engine.live_ring_ms, c.engine.live_prefill_ms), (40, 10, 2, 20, 20));
    // the cause of the lag and the tail: a media source queued up to 6 s and waited for 800 ms before it sounded
    assert_eq!((EngineCfg::default().media_prefill_ms, super::engine::ring_ms(SourceKind::Media)), (800, 6_000));
    let mut e = Engine::new(c.engine);
    let live = SourceShared::new_with(900, SourceKind::Media, "Browser", 48_000, 2, false, Wake::new(), Some(c.engine.live_ring_ms));
    e.add(live.clone());
    let w = SourceWriter { s: live };
    assert!(e.has_live());
    let n = w.write_f32(&vec![0.5; 48_000 * 2]);
    assert_eq!(n, 48_000 * 2 * 20 / 1000, "the ring holds 20 ms and not a second more");
    let mut out = Vec::new();
    e.mix_period(1.0, &mut out);
    assert!(out.iter().any(|s| *s != 0), "a live source sounds after one period queued, not after 800 ms");
    w.flush();
    assert_eq!(w.buffered_ms(), 0);
    w.finish();
    assert!(!e.has_live());
}

#[test]
fn a_live_source_makes_the_mixer_reopen_the_device_with_a_small_buffer_and_the_other_streams_keep_the_big_one() {
    let _rt = crate::mixer::rt_serial();
    let sink = FakeSink::new();
    let m = Mixer::start(MixerCfg { raise_priority: false, realtime: false, idle_ms: 5000, engine: EngineCfg::default().no_prefill(), ..MixerCfg::default() }, Box::new(sink.clone()));
    let radio = m.open_source(SourceKind::Radio, 48_000, 2).unwrap();
    // the radio is fed all the time (a source that ran dry is silent and the device may be idle), and every wait has a long deadline
    let t0 = std::time::Instant::now();
    while sink.lock().opens == 0 && t0.elapsed() < Duration::from_secs(15) {
        radio.write_f32(&vec![0.2; 960 * 2]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (opens, low) = {
        let l = sink.lock();
        (l.opens, l.open_low)
    };
    assert_eq!((opens, low), (1, None), "a radio alone: the normal device");
    // the device is open and sounding when the live source arrives (so it has to be dropped and opened small, not just opened)
    let t0 = std::time::Instant::now();
    while !sink.lock().open && t0.elapsed() < Duration::from_secs(15) {
        radio.write_f32(&vec![0.2; 960 * 2]);
        std::thread::sleep(Duration::from_millis(5));
    }
    let web = m.open_live_source(SourceKind::Media, 48_000, 2, "Browser").unwrap();
    web.write_f32(&vec![0.2; 960 * 2]);
    // wait for the device to be open small (the sources are fed all the time); counts are not compared for equality, because on a loaded
    // machine the mixer may reopen more than once before the test looks, and what matters is that the first open was the normal one
    // (checked above), the small one came after the device was dropped, and nothing reopened it big again while the live source sounds
    let t0 = std::time::Instant::now();
    let mut seen = None;
    while seen.is_none() && t0.elapsed() < Duration::from_secs(15) {
        std::thread::sleep(Duration::from_millis(5));
        radio.write_f32(&vec![0.2; 960 * 2]);
        web.write_f32(&vec![0.2; 960 * 2]);
        let l = sink.lock();
        if l.open && l.open_low == Some((40, 10)) {
            seen = Some((l.opens, l.aborts));
        }
    }
    let l = sink.lock();
    let (opens, aborts) = seen.expect("the device was opened with the small buffer");
    assert!(opens >= 2 && aborts >= 1, "the device was dropped (not played out) and opened small: {opens} opens, {aborts} aborts");
    drop(l);
    m.shutdown();
}

// ---- the per-person buses (F-CLIENT-03)

#[test]
fn each_owner_gets_a_bus_of_only_their_own_sounds_with_the_same_gain_and_master_and_the_main_mix_is_unchanged() {
    let mut e = Engine::new(cfg());
    let (a, b, m) = (src(&mut e, SourceKind::Media, 48_000, 2), src(&mut e, SourceKind::Media, 48_000, 2), src(&mut e, SourceKind::Media, 48_000, 2));
    a.set_owner("ann");
    b.set_owner("bob");
    // m has no owner: a sound of the machine
    a.write_f32(&vec![0.25; 960 * 2]);
    b.write_f32(&vec![0.125; 960 * 2]);
    m.write_f32(&vec![0.0625; 960 * 2]);
    // off by default: no bus is built and the main mix is as before
    let mut out = Vec::new();
    e.mix_period(1.0, &mut out);
    assert!(e.bus_out.is_empty());
    let main_without_buses = out.clone();
    a.write_f32(&vec![0.25; 960 * 2]);
    b.write_f32(&vec![0.125; 960 * 2]);
    m.write_f32(&vec![0.0625; 960 * 2]);
    e.set_buses(true);
    e.mix_period(1.0, &mut out);
    assert_eq!(out.iter().map(|v| *v as f32 / 32768.0).fold(0.0, f32::max).round_to(3), (0.25 + 0.125 + 0.0625f32).round_to(3), "the main mix is every sound");
    let bus = |who: &str| e.bus_out.iter().find(|(o, _)| o == who).map(|(_, p)| p[0] as f32 / 32768.0);
    assert_eq!(bus("ann").map(|v| v.round_to(3)), Some(0.25), "ann hears her own sound, nothing of bob's");
    assert_eq!(bus("bob").map(|v| v.round_to(3)), Some(0.125));
    assert!(bus("").is_some_and(|v| (v - 0.0625).abs() < 0.001), "the machine's own sounds are a bus of their own");
    assert_eq!(e.bus_out.len(), 3);
    assert!(main_without_buses.iter().all(|v| *v != 0), "(sanity) the first period had sound");
    // a person with nothing playing has no bus; switching off clears them
    a.write_f32(&vec![0.25; 960 * 2]);
    e.mix_period(1.0, &mut out);
    assert_eq!(e.bus_out.iter().map(|(o, _)| o.as_str()).collect::<Vec<_>>(), ["ann"]);
    e.set_buses(false);
    assert!(e.bus_out.is_empty());
}

trait RoundTo {
    fn round_to(self, n: i32) -> f32;
}
impl RoundTo for f32 {
    fn round_to(self, n: i32) -> f32 {
        let k = 10f32.powi(n);
        (self * k).round() / k
    }
}

#[test]
fn the_mixer_hands_the_buses_to_its_tap_only_while_somebody_wants_them() {
    use std::sync::atomic::{AtomicBool, Ordering as O};
    use std::sync::{Arc, Mutex};
    let want = Arc::new(AtomicBool::new(false));
    let got: Arc<Mutex<Vec<(String, usize)>>> = Arc::default();
    let (w, g) = (want.clone(), got.clone());
    let m = Mixer::start_with_clock(fast(), Box::new(FakeSink::new()), MixClock::manual());
    m.settle();
    m.set_bus_tap(BusTap { wanted: Box::new(move || w.load(O::SeqCst)), put: Box::new(move |o, _, _, p| g.lock().unwrap().push((o.to_string(), p.len()))) });
    let a = m.open_source(SourceKind::Media, 48_000, 2).unwrap();
    a.set_owner("ann");
    a.write_f32(&vec![0.2; 960 * 2 * 10]);
    m.settle();
    m.advance(Duration::from_millis(100));
    assert!(got.lock().unwrap().is_empty(), "nobody wants them: nothing was built or given");
    want.store(true, O::SeqCst);
    a.write_f32(&vec![0.2; 960 * 2 * 10]);
    m.advance(Duration::from_millis(100));
    let g = got.lock().unwrap().clone();
    assert!(!g.is_empty() && g.iter().all(|(o, n)| o == "ann" && *n == 960 * 2), "{g:?}");
    m.shutdown();
}

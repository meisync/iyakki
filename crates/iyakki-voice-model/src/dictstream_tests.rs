//! Tests of seamless dictation: scripted audio with short and long gaps, a room with noise, a fake microphone and a scripted speech engine (no clock, no device).

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `ms` of a voice (a square wave of the given loudness).
fn voice(ms: usize, amp: i16) -> Vec<i16> {
    (0..ms * RATE / 1000).map(|i| if (i / 8) % 2 == 0 { amp } else { -amp }).collect()
}

/// `ms` of the noise of a room (a repeatable scatter of the given size).
fn room(ms: usize, amp: i16) -> Vec<i16> {
    let mut x: u32 = 12345;
    (0..ms * RATE / 1000)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (((x >> 16) as i32 % (2 * i32::from(amp) + 1)) - i32::from(amp)) as i16
        })
        .collect()
}

fn cat(parts: &[Vec<i16>]) -> Vec<i16> {
    parts.iter().flatten().copied().collect()
}

fn cuts(pause: u32, audio: &[i16]) -> Vec<Cut> {
    let mut e = Endpointer::new(pause, MAX_CHUNK_MS);
    let mut out = Vec::new();
    // fed in odd pieces, as a microphone gives it
    for piece in audio.chunks(1234) {
        out.extend(e.feed(piece));
    }
    out.extend(e.finish());
    out
}

fn say_gap_say(gap_ms: usize) -> Vec<i16> {
    cat(&[room(400, 20), voice(1000, 3000), room(gap_ms, 20), voice(1000, 3000), room(1500, 20)])
}

#[test]
fn the_default_pause_is_0_6_seconds_where_the_old_one_was_1_5() {
    assert_eq!(DEFAULT_PAUSE_MS, 600);
    assert_eq!(PauseChoice::Normal.ms(), 600);
    assert_eq!([PauseChoice::Fast.ms(), PauseChoice::Normal.ms(), PauseChoice::Patient.ms()], [400, 600, 1000]);
    assert_eq!(PauseChoice::from_ms(1000), Some(PauseChoice::Patient));
    assert_eq!(PauseChoice::from_ms(777), None);
    assert_eq!(PauseChoice::parse(" fast "), Some(PauseChoice::Fast));
    assert_eq!(PauseChoice::parse("slow"), None);
}

#[test]
fn a_gap_shorter_than_the_pause_stays_one_chunk_and_a_longer_one_cuts() {
    // 0.5 s between two phrases: one chunk at Normal (0.6 s)
    let c = cuts(600, &say_gap_say(500));
    assert_eq!(c.len(), 1, "{:?}", c.iter().map(|x| x.pcm.len()).collect::<Vec<_>>());
    // 0.8 s: two chunks, the first cut by the pause
    let c = cuts(600, &say_gap_say(800));
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].why, CutWhy::Pause);
    assert_eq!(c[1].why, CutWhy::Pause);
    // both chunks hold a second of talking (and not much else)
    for x in &c {
        let secs = x.pcm.len() as f32 / RATE as f32;
        assert!((1.0..1.8).contains(&secs), "{secs}");
    }
}

#[test]
fn fast_normal_and_patient_cut_at_0_4_0_6_and_1_0_seconds() {
    let gap = |ms| say_gap_say(ms);
    assert_eq!(cuts(PauseChoice::Fast.ms(), &gap(500)).len(), 2, "0.5 s cuts at Fast");
    assert_eq!(cuts(PauseChoice::Normal.ms(), &gap(500)).len(), 1, "0.5 s does not cut at Normal");
    assert_eq!(cuts(PauseChoice::Normal.ms(), &gap(800)).len(), 2, "0.8 s cuts at Normal");
    assert_eq!(cuts(PauseChoice::Patient.ms(), &gap(800)).len(), 1, "0.8 s does not cut at Patient");
    assert_eq!(cuts(PauseChoice::Patient.ms(), &gap(1300)).len(), 2, "1.3 s cuts at Patient");
}

#[test]
fn a_dip_inside_a_word_is_never_a_cut() {
    // a long word with three 120 ms dips: still one chunk, whole
    let word = cat(&[voice(300, 3000), room(120, 20), voice(300, 3000), room(120, 20), voice(300, 3000), room(120, 20), voice(300, 3000)]);
    let c = cuts(PauseChoice::Fast.ms(), &cat(&[room(300, 20), word.clone(), room(1000, 20)]));
    assert_eq!(c.len(), 1);
    assert!(c[0].pcm.len() >= word.len(), "the whole word is inside the chunk");
}

#[test]
fn the_start_of_a_soft_word_is_kept() {
    let audio = cat(&[room(1000, 20), voice(60, 400), voice(800, 3000), room(1000, 20)]);
    let c = cuts(600, &audio);
    assert_eq!(c.len(), 1);
    // the 60 ms soft start is inside (the chunk begins before the loud part)
    assert!(c[0].pcm.len() >= 860 * RATE / 1000, "{}", c[0].pcm.len());
}

#[test]
fn a_noisy_room_is_learned_and_noise_alone_makes_no_chunk() {
    // a steady rumble of rms about 300 (more than a quiet room's speech floor) with no talking at all
    let c = cuts(600, &room(6000, 520));
    assert!(c.is_empty(), "noise alone is not talking: {}", c.len());
    // the same room with talking in the middle: one chunk, cut at the pause
    let audio = cat(&[room(3000, 520), voice(1200, 5000), room(2500, 520)]);
    let c = cuts(600, &audio);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].why, CutWhy::Pause);
}

#[test]
fn soft_talking_in_a_quiet_room_is_heard() {
    let audio = cat(&[room(1500, 10), voice(900, 450), room(1500, 10)]);
    assert_eq!(cuts(600, &audio).len(), 1, "the floor follows the quiet room, so soft words count");
}

#[test]
fn the_floor_follows_a_louder_room_slowly_and_a_quieter_one_at_once() {
    let mut e = Endpointer::new(600, MAX_CHUNK_MS);
    e.feed(&room(1000, 20));
    let quiet = e.floor().unwrap();
    e.feed(&room(8000, 400));
    let loud = e.floor().unwrap();
    assert!(loud > quiet * 3.0, "{quiet} -> {loud}");
    e.feed(&room(500, 20));
    assert!(e.floor().unwrap() < loud / 2.0, "a quieter room is followed at once");
}

#[test]
fn a_click_is_not_talking() {
    let audio = cat(&[room(800, 20), voice(60, 6000), room(2000, 20)]);
    assert!(cuts(600, &audio).is_empty());
}

#[test]
fn talking_that_never_pauses_is_cut_at_the_longest_chunk_at_its_quietest_moment_and_nothing_is_lost() {
    // 30 s of talking with a short breath (a 100 ms dip) near 11 s
    let audio = cat(&[room(300, 20), voice(10_900, 3000), room(100, 20), voice(19_000, 3000), room(1500, 20)]);
    let c = cuts(600, &audio);
    assert!(c.len() >= 3, "{}", c.len());
    for x in &c {
        assert!(x.pcm.len() as u32 * 1000 / RATE as u32 <= MAX_CHUNK_MS + OVERLAP_MS + 200, "{}", x.pcm.len());
    }
    assert_eq!(c[0].why, CutWhy::Longest);
    // the first cut is at the breath (about 11.2 s), not at 12 s in the middle of a word
    let first = c[0].pcm.len() * 1000 / RATE;
    assert!((10_900..11_500).contains(&first), "{first}");
    // no talking is lost: with the overlap the chunks hold at least all of it
    let total: usize = c.iter().map(|x| x.pcm.len()).sum();
    assert!(total >= 30_000 * RATE / 1000, "{total}");
}

#[test]
fn the_words_of_a_seam_are_not_written_twice() {
    assert_eq!(join_overlap("please buy milk and", "milk and eggs tomorrow"), "please buy milk and eggs tomorrow");
    assert_eq!(join_overlap("one two", "three four"), "one two three four");
    assert_eq!(join_overlap("", "hello"), "hello");
    assert_eq!(join_overlap("hello", ""), "hello");
    // a case or comma difference on the seam still counts as the same word
    assert_eq!(join_overlap("so we went to the", "The market, and"), "so we went to the market, and");
    // one repeated short word that is really said twice is not eaten when it is the whole of the new chunk's start only once
    assert_eq!(join_overlap("no", "no way"), "no way");
}

// ---- the pipeline ------------------------------------------------------------------------------------------------

/// A microphone that hands out scripted sound in pieces and says how loud it is.
struct Mic {
    pieces: Mutex<VecDeque<Vec<i16>>>,
    tail: Mutex<Vec<i16>>,
    cancelled: Arc<AtomicUsize>,
}

impl Mic {
    fn new(pieces: Vec<Vec<i16>>) -> (Mic, Arc<AtomicUsize>) {
        let c = Arc::new(AtomicUsize::new(0));
        (Mic { pieces: Mutex::new(pieces.into()), tail: Mutex::new(Vec::new()), cancelled: c.clone() }, c)
    }
}

impl Capture for Mic {
    fn level(&self) -> f32 {
        0.5
    }
    fn elapsed(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn is_full(&self) -> bool {
        false
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn drain(&mut self) -> Vec<i16> {
        lock(&self.pieces).pop_front().unwrap_or_default()
    }
    fn stop(self: Box<Self>) -> Result<Vec<i16>, String> {
        Ok(std::mem::take(&mut *lock(&self.tail)))
    }
    fn cancel(self: Box<Self>) {
        self.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}

/// A speech engine that answers by the length of the chunk (seconds rounded), or fails on request.
fn engine(fail_on: &'static [usize], calls: Arc<AtomicUsize>) -> Transcribe {
    Arc::new(move |_pcm: &[i16]| {
        let k = calls.fetch_add(1, Ordering::SeqCst) + 1;
        if fail_on.contains(&k) {
            return Err("The speech server did not answer.".to_string());
        }
        Ok(format!("phrase{k}"))
    })
}

fn phrases(n: usize, gap_ms: usize) -> Vec<Vec<i16>> {
    let mut v = vec![room(300, 20)];
    for _ in 0..n {
        v.push(voice(1000, 3000));
        v.push(room(gap_ms, 20));
    }
    v
}

#[test]
fn words_arrive_while_the_microphone_stays_on_and_in_order() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, cancelled) = Mic::new(phrases(3, 900).into_iter().flat_map(|p| p.chunks(3200).map(<[i16]>::to_vec).collect::<Vec<_>>()).collect());
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls));
    let mut texts = Vec::new();
    for _ in 0..200 {
        s.pump();
        while s.work_one() {}
        texts.extend(s.take_events().into_iter().filter_map(|e| if let StreamEvent::Text { n, text } = e { Some((n, text)) } else { None }));
    }
    // the first two phrases were written before the recording was ended; the third waits for its pause which also came
    assert_eq!(texts, vec![(1, "phrase1".to_string()), (2, "phrase2".to_string()), (3, "phrase3".to_string())]);
    assert_eq!(cancelled.load(Ordering::SeqCst), 0, "nothing stopped the microphone");
}

#[test]
fn the_newest_chunk_is_provisional_until_the_engine_returns() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, _) = Mic::new(vec![cat(&[room(300, 20), voice(1000, 3000), room(900, 20)])]);
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls));
    s.pump();
    assert_eq!(s.waiting(), 1);
    assert!(s.take_events().iter().all(|e| !matches!(e, StreamEvent::Text { .. })), "no words before the engine has answered");
    assert!(s.work_one());
    let ev = s.take_events();
    assert_eq!(ev[0], StreamEvent::Working { n: 1 }, "the screen is told the chunk is with the engine");
    assert_eq!(ev[1], StreamEvent::Text { n: 1, text: "phrase1".into() });
}

#[test]
fn a_chunk_the_engine_fails_on_is_marked_and_the_rest_goes_on() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, _) = Mic::new(phrases(3, 900).into_iter().map(|p| p).collect());
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[2], calls));
    for _ in 0..10 {
        s.pump();
        while s.work_one() {}
    }
    let ev: Vec<StreamEvent> = s.take_events().into_iter().filter(|e| !matches!(e, StreamEvent::Working { .. } | StreamEvent::Behind { .. })).collect();
    assert_eq!(ev.len(), 3, "{ev:?}");
    assert!(matches!(&ev[0], StreamEvent::Text { n: 1, .. }));
    assert!(matches!(&ev[1], StreamEvent::NotUnderstood { n: 2, why } if why.contains("did not answer")));
    assert!(matches!(&ev[2], StreamEvent::Text { n: 3, text } if text == "phrase3"));
    assert_eq!(words_of(&ev), "phrase1 [not understood] phrase3");
}

#[test]
fn when_the_engine_falls_behind_it_says_so_and_no_audio_is_dropped() {
    let calls = Arc::new(AtomicUsize::new(0));
    // eight phrases arrive at once and nobody has worked yet: the queue holds four, the backlog the rest
    let (mic, _) = Mic::new(vec![phrases(8, 900).concat()]);
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls));
    s.pump();
    assert_eq!(s.waiting(), 8);
    let ev = s.take_events();
    assert!(ev.iter().any(|e| matches!(e, StreamEvent::Behind { queued } if *queued >= BEHIND_AT)), "{ev:?}");
    let mut got = Vec::new();
    while s.work_one() {
        s.pump();
    }
    got.extend(s.take_events().into_iter().filter_map(|e| if let StreamEvent::Text { n, .. } = e { Some(n) } else { None }));
    assert_eq!(got, (1..=8).collect::<Vec<_>>(), "every chunk was heard, in order");
    assert_eq!(s.waiting(), 0);
}

#[test]
fn ending_the_recording_reads_the_last_chunk_without_waiting_for_a_pause() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, _) = Mic::new(vec![cat(&[room(300, 20), voice(1000, 3000), room(900, 20), voice(700, 3000)])]);
    *lock(&mic.tail) = room(100, 20);
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls));
    s.pump();
    let ev = s.finish();
    let texts: Vec<&StreamEvent> = ev.iter().filter(|e| matches!(e, StreamEvent::Text { .. })).collect();
    assert_eq!(texts.len(), 2, "{ev:?}");
}

#[test]
fn a_cancelled_recording_keeps_nothing_and_lets_the_microphone_go() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, cancelled) = Mic::new(vec![cat(&[voice(1000, 3000), room(900, 20)])]);
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls.clone()));
    s.pump();
    s.cancel();
    assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was sent to the engine");
}

#[test]
fn the_screen_never_waits_while_the_engine_is_busy() {
    let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
    let hold_rx = Mutex::new(hold_rx);
    let slow: Transcribe = Arc::new(move |_p: &[i16]| {
        let _ = lock(&hold_rx).recv_timeout(Duration::from_secs(10));
        Ok("slow words".to_string())
    });
    let (mic, _) = Mic::new(phrases(2, 900));
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), slow).spawn();
    // wait for the engine to take the first chunk
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || s.take_events().iter().any(|e| matches!(e, StreamEvent::Working { n: 1 })));
    // the engine is stuck, but reading the mailbox returns at once, many times
    // no clock: the engine is parked on `hold_tx` (released below), so a read that waited for it would hang and fail the whole run
    for _ in 0..1000 {
        let _ = s.take_events();
        let _ = s.waiting();
    }
    let _ = hold_tx.send(());
    let _ = hold_tx.send(());
    let ev = s.finish();
    assert!(ev.iter().any(|e| matches!(e, StreamEvent::Text { .. })), "{ev:?}");
}

#[test]
fn the_threaded_pipeline_writes_each_phrase_while_the_microphone_stays_on() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (mic, cancelled) = Mic::new(phrases(3, 900).into_iter().flat_map(|p| p.chunks(3200).map(<[i16]>::to_vec).collect::<Vec<_>>()).collect());
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), engine(&[], calls)).spawn();
    let mut texts = Vec::new();
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        texts.extend(s.take_events().into_iter().filter_map(|e| if let StreamEvent::Text { text, .. } = e { Some(text) } else { None }));
        texts.len() >= 3
    });
    assert_eq!(texts, vec!["phrase1", "phrase2", "phrase3"], "all three arrived without a stop");
    assert_eq!(cancelled.load(Ordering::SeqCst), 0);
    let rest = s.finish();
    assert!(rest.iter().all(|e| !matches!(e, StreamEvent::Text { .. })), "nothing was said twice: {rest:?}");
}

#[test]
fn a_streamer_stops_at_the_five_minute_limit_and_gives_words_not_sound() {
    let (mic, _) = Mic::new(vec![]);
    let cfg = StreamCfg { max_secs: 0, ..StreamCfg::default() };
    let mut s = Streamer::new(Box::new(mic), cfg, engine(&[], Arc::new(AtomicUsize::new(0))));
    assert!(Capture::is_full(&s), "the limit is the streamer's own (the recorder's buffer is emptied as it goes)");
    assert!(Capture::streams(&s) && !Capture::keeps_sound(&s));
    assert!(Capture::is_alive(&mut s));
}

#[test]
fn the_words_the_overlap_heard_twice_are_written_once_only_after_a_cut_for_length() {
    let said = Arc::new(Mutex::new(VecDeque::from(vec!["so we went to the market and", "market and bought fruit", "fruit again"])));
    let t: Transcribe = {
        let said = said.clone();
        Arc::new(move |_p: &[i16]| Ok(lock(&said).pop_front().unwrap_or("").to_string()))
    };
    // 26 s of talking with a breath every 11 s: two cuts for length and a last chunk; the last one repeats "fruit" on a seam that was a cut for length too
    let audio = cat(&[room(300, 20), voice(10_900, 3000), room(100, 20), voice(10_900, 3000), room(100, 20), voice(3_000, 3000), room(1500, 20)]);
    let (mic, _) = Mic::new(vec![audio]);
    let s = Streamer::new(Box::new(mic), StreamCfg::default(), t);
    s.pump();
    while s.work_one() {}
    let ev = s.take_events();
    assert_eq!(words_of(&ev), "so we went to the market and bought fruit again", "{ev:?}");
}

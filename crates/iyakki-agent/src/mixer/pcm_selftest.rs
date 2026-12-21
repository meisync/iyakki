//! The self-test of the built-in player on a real kernel (`iyakki.selftest=soundplayer`, `dist/qemu/sound-player-test.sh`): a tone is
//! played for some seconds through the mixer into the kernel's playback device, with no fallback, and the checks say whether the device
//! opened, whether it paced the player (no sleeps on the mixer's own clock, about one wake-up per period), whether it ran dry, and what
//! the mixer thread used of a processor. The same run works on a fake card, which is how the unit test runs it.

use super::pcm::{DeviceSink, PcmOpener};
use super::sink::Sink;
use super::{MixClock, Mixer, MixerCfg, SourceKind};
use std::time::{Duration, Instant};

/// What a run may use and how long it plays.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The output, as the selector names it (`plughw:0,0`).
    pub target: String,
    pub seconds: u64,
    /// The mixer thread may use this much of one processor, percent.
    pub cpu_limit: f32,
    /// Ask for the realtime priority as the machine's mixer does (a unit test does not).
    pub raise_priority: bool,
}

/// The self-test never plays through the old route: a device that does not open is a failed check, not a quiet success.
struct NoFallback;

impl Sink for NoFallback {
    fn open(&mut self, _rate: u32, _channels: usize) -> Result<(), String> {
        Err("the self-test plays through the kernel device only".into())
    }
    fn write(&mut self, _pcm: &[i16]) -> Result<(), String> {
        Err("not open".into())
    }
    fn close(&mut self) {}
    fn is_open(&self) -> bool {
        false
    }
    fn name(&self) -> String {
        "none".into()
    }
}

/// Processor seconds this process has used.
fn process_cpu() -> f64 {
    // SAFETY: reads this process's own resource usage into a zeroed struct.
    let ru = unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut ru);
        ru
    };
    (ru.ru_utime.tv_sec as f64 + ru.ru_stime.tv_sec as f64) + (ru.ru_utime.tv_usec as f64 + ru.ru_stime.tv_usec as f64) / 1e6
}

/// Play and judge. Returns `(name, passed, detail)` for the result lines.
pub fn run(opener: Box<dyn PcmOpener>, clock: MixClock, plan: &Plan) -> Vec<(String, bool, String)> {
    let target = plan.target.clone();
    let sink = DeviceSink::new(opener, Box::new(NoFallback), Box::new(move || Some(target.clone())), Box::new(|| 1), Box::new(|| true));
    let m = Mixer::start_with_clock(MixerCfg { raise_priority: plan.raise_priority, ..MixerCfg::default() }, Box::new(sink), clock);
    let mut out: Vec<(String, bool, String)> = Vec::new();
    // a radio station's sound: 44.1 kHz stereo handed over in MP3 frames of 1152, so the resampler works as it does for the RADIO. One
    // second of a 440 Hz tone is exactly 440 waves, so the frames cut from it in a circle join without a step (a listener counts 440 Hz)
    let second: Vec<i16> = (0..44_100)
        .flat_map(|i| {
            let v = ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / 44_100.0).sin() * 9000.0) as i16;
            [v, v]
        })
        .collect();
    let mut frame: Vec<i16> = Vec::with_capacity(1152 * 2);
    let mut at = 0usize;
    let w = match m.open_source(SourceKind::Radio, 44_100, 2) {
        Ok(w) => w,
        Err(e) => {
            out.push(("source".into(), false, e.to_string()));
            m.shutdown();
            return out;
        }
    };
    let (t0, c0) = (Instant::now(), process_cpu());
    let frames = plan.seconds * 44_100 / 1152;
    let mut fed = 0u64;
    for _ in 0..frames {
        // blocks while the ring is full: the card paces the feeder as it paces a decoder
        frame.clear();
        for k in 0..1152 {
            let i = ((at + k) % 44_100) * 2;
            frame.extend_from_slice(&second[i..i + 2]);
        }
        at = (at + 1152) % 44_100;
        if w.write_i16_wait(&frame, Duration::from_secs(5)).is_err() {
            break;
        }
        fed += 1;
    }
    // the ring holds some seconds: the sound is over when the card has taken all of it, and the device is looked at while it plays
    w.finish();
    let mut device = String::new();
    let mut last_error = None;
    let end = Instant::now() + Duration::from_secs(plan.seconds + 20);
    while !w.is_done() && Instant::now() < end {
        let st = m.stats();
        if st.sink_detail.contains("kernel device") {
            device = st.sink_detail;
        }
        if st.last_error.is_some() {
            last_error = st.last_error;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let (wall, used) = (t0.elapsed().as_secs_f64(), process_cpu() - c0);
    let st = m.stats();
    let want = plan.seconds as f64;
    let open = !device.is_empty();
    out.push(("device".into(), open, if open { device } else { format!("not open: {}", last_error.or(st.last_error.clone()).unwrap_or_else(|| st.sink.clone())) }));
    out.push(("fed".into(), fed == frames, format!("{fed} of {frames} frames taken")));
    out.push(("pace".into(), wall > want * 0.80 && wall < want * 1.20, format!("{wall:.1} s for {want:.0} s of sound")));
    out.push(("periods".into(), st.periods as f64 > want * 50.0 * 0.80, format!("{} periods of 20 ms", st.periods)));
    out.push(("no-pacing-sleeps".into(), st.pacing_sleeps == 0, format!("{} sleeps on the mixer's own clock", st.pacing_sleeps)));
    out.push(("wake-ups".into(), st.loops <= st.periods + st.periods / 10 + 50, format!("{} wake-ups for {} periods", st.loops, st.periods)));
    out.push(("card-underruns".into(), st.sink_late == 0, format!("{} (source underruns {})", st.sink_late, st.underruns)));
    out.push(("mix-thread-cpu".into(), st.thread_cpu_percent <= plan.cpu_limit, format!("{:.2} percent of a core (mixing itself {:.2}; limit {:.0}; priority {}; whole process {:.2})", st.thread_cpu_percent, st.cpu_percent, plan.cpu_limit, st.priority, used / wall.max(0.001) * 100.0)));
    drop(w);
    m.shutdown();
    out
}

/// The run on this machine's first sound card (`iyakki.testsound=SECONDS[,card,device]`, default 60 seconds on card 0 device 0).
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub fn run_on_the_kernel(spec: &str) -> Vec<(String, bool, String)> {
    let mut it = spec.split(',');
    let seconds = it.next().and_then(|s| s.parse().ok()).unwrap_or(60u64).clamp(1, 600);
    let card: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let device: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    // a card starts muted or low and nothing of a session (which sets the card's own controls) has run in a self-test boot: open the
    // usual output controls fully, so that the listener outside (the emulator's sound file) hears what the device was given
    let opened: Vec<&str> = ["Master", "PCM", "Line Out", "Speaker", "Headphone"]
        .into_iter()
        .filter(|c| iyakki_core_local::starters::amixer_text(&["-c".to_string(), card.to_string(), "-q".to_string(), "sset".to_string(), c.to_string(), "100%".to_string(), "unmute".to_string()]).is_ok())
        .collect();
    let mut out = vec![("card-volume".to_string(), !opened.is_empty(), if opened.is_empty() { "no output control of the card could be set".to_string() } else { format!("set to full: {}", opened.join(", ")) })];
    out.extend(run(Box::new(super::pcm::KernelOpener), MixClock::real(), &Plan { target: format!("plughw:{card},{device}"), seconds, cpu_limit: 25.0, raise_priority: true }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::pcm::FakePcm;

    fn plan(target: &str) -> Plan {
        Plan { target: target.into(), seconds: 2, cpu_limit: 100.0, raise_priority: false }
    }

    #[test]
    fn two_seconds_on_a_card_that_paces_pass_every_check_and_name_the_device() {
        let _rt = crate::mixer::rt_serial();
        let clock = MixClock::real();
        let card = FakePcm::new(&clock);
        let checks = run(Box::new(card.clone()), clock, &plan("plughw:0,0"));
        let failed: Vec<_> = checks.iter().filter(|c| !c.1).collect();
        assert!(failed.is_empty(), "{failed:?}");
        let names: Vec<&str> = checks.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["device", "fed", "pace", "periods", "no-pacing-sleeps", "wake-ups", "card-underruns", "mix-thread-cpu"]);
        assert!(checks[0].2.starts_with("kernel device hw:0,0 "), "{}", checks[0].2);
        // the tone reached the card, not silence
        assert!(card.samples().iter().any(|&s| s.unsigned_abs() > 4000));
    }

    #[test]
    fn an_output_that_is_not_a_card_fails_the_device_check_and_never_plays_through_another_route() {
        let _rt = crate::mixer::rt_serial();
        let clock = MixClock::real();
        let card = FakePcm::new(&clock);
        let checks = run(Box::new(card.clone()), clock, &Plan { seconds: 1, ..plan("bluealsa") });
        let device = checks.iter().find(|c| c.0 == "device").expect("the device check is there");
        assert!(!device.1 && device.2.contains("not open"), "{device:?}");
        assert!(card.samples().is_empty(), "nothing was written to a card");
    }
}

//! The log of the program `iyakki-ui` (KI-5603). The shell runs as its own program since the UI split and had no logger at all: every
//! `log::info!` of the shell and the apps (`touch: ... -> display`, `input: ... takes fingers`, the sign-in and display lines) went nowhere, so
//! `iyakki dev dmesg --grep` and the hardware recipes never saw them. The records now go to the kernel log in the form the core uses
//! (`<6>iyakki: [iyakki INFO ] text`), else to standard error.

use std::io::Write;
use std::sync::Mutex;

/// The kernel level of a record (the core's mapping).
fn kernel_level(l: log::Level) -> u8 {
    match l {
        log::Level::Error => 3,
        log::Level::Warn => 4,
        log::Level::Info => 6,
        log::Level::Debug | log::Level::Trace => 7,
    }
}

/// The `/dev/kmsg` records of one log record: one per line, each cut to a size the kernel takes.
pub fn records(level: log::Level, args: &std::fmt::Arguments) -> Vec<String> {
    let text = format!("[iyakki {:5}] {}", level, args);
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut end = l.len().min(900);
            while !l.is_char_boundary(end) {
                end -= 1;
            }
            format!("<{}>iyakki: {}\n", kernel_level(level), &l[..end])
        })
        .collect()
}

/// A logger that writes the records to a sink; `None` writes them to standard error.
pub struct Logger {
    sink: Mutex<Option<Box<dyn Write + Send>>>,
}

impl Logger {
    pub fn to(sink: Box<dyn Write + Send>) -> Logger {
        Logger { sink: Mutex::new(Some(sink)) }
    }
    pub fn to_stderr() -> Logger {
        Logger { sink: Mutex::new(None) }
    }
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::max_level()
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let mut g = self.sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for l in records(r.level(), r.args()) {
            let _ = match g.as_mut() {
                Some(s) => s.write_all(l.as_bytes()),
                None => std::io::stderr().write_all(l.as_bytes()),
            };
        }
    }
    fn flush(&self) {}
}

/// Install the logger of the program: the kernel log when it can be opened, standard error otherwise. Level from `IYAKKI_LOG`, default info.
pub fn install() {
    let logger = match std::fs::OpenOptions::new().write(true).open("/dev/kmsg") {
        Ok(f) => Logger::to(Box::new(f)),
        Err(_) => Logger::to_stderr(),
    };
    let lvl = std::env::var("IYAKKI_LOG").ok().and_then(|s| s.parse().ok()).unwrap_or(log::LevelFilter::Info);
    if log::set_logger(Box::leak(Box::new(logger))).is_ok() {
        log::set_max_level(lvl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;
    static LEVEL: Mutex<()> = Mutex::new(()); // the max level is one per process

    #[derive(Clone, Default)]
    struct Sink(std::sync::Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_touch_line_reaches_the_kernel_log_in_the_form_the_core_uses() {
        let _g = LEVEL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let sink = Sink::default();
        let l = Logger::to(Box::new(sink.clone()));
        log::set_max_level(log::LevelFilter::Info);
        l.log(&log::Record::builder().level(log::Level::Info).args(format_args!("touch: 27c0:0859 wch.cn TouchScreen -> DP-1 (auto: only display)")).build());
        let got = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
        assert_eq!(got, "<6>iyakki: [iyakki INFO ] touch: 27c0:0859 wch.cn TouchScreen -> DP-1 (auto: only display)\n");
    }

    #[test]
    fn levels_map_lines_split_and_long_lines_are_cut_on_a_character() {
        assert_eq!(records(log::Level::Warn, &format_args!("a\n\nb")), vec!["<4>iyakki: [iyakki WARN ] a\n".to_string(), "<4>iyakki: b\n".to_string()]);
        assert!(records(log::Level::Error, &format_args!("x")).iter().all(|r| r.starts_with("<3>")));
        let long = "é".repeat(800);
        let r = records(log::Level::Info, &format_args!("{long}"));
        assert!(r[0].len() <= 900 + 40 && r[0].is_char_boundary(r[0].len() - 1));
    }

    #[test]
    fn a_record_above_the_level_is_dropped() {
        let _g = LEVEL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let sink = Sink::default();
        let l = Logger::to(Box::new(sink.clone()));
        log::set_max_level(log::LevelFilter::Warn);
        l.log(&log::Record::builder().level(log::Level::Info).args(format_args!("quiet")).build());
        log::set_max_level(log::LevelFilter::Info);
        assert!(sink.0.lock().unwrap().is_empty());
    }
}

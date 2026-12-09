//! F-SDK-9950b: download a file of any size from a place into a local file, in pieces. WHAT: [`LocalSink`] is where the bytes go (the person's chosen local file; the host gives the real one,
//! [`MemSink`] is the in-memory one for tests and the browser preview); [`Download`] reads the place in ranges of at most [`RANGE_BYTES`] (one range per tick of the window, so the window keeps
//! answering and the memory stays at one piece), hands each piece to the sink and counts the progress. A download that stops (the network, a full disk, a closed window) leaves what arrived in the
//! sink; starting it again asks the sink how many bytes it holds and the place reads from there, so nothing is fetched twice. The place checks the md5 of the whole at the last range; a file that
//! did not arrive intact is thrown away by the sink. WHY here: the app must not care which place a file is in or where it goes. NOT here: a network, a token, a path of the machine (the sink and the
//! place do those). HOW to remove: delete this file, `drive2_tests.rs` and the lines in `lib.rs` that use them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use iyakki_ui_sdk::places::{PlaceError, Places};

/// The most bytes one range carries (the same as the core's `MAX_RANGE_BYTES`): the most memory a download holds.
pub const RANGE_BYTES: usize = 4 << 20;

/// Where a download goes. Names are one plain file name (the last part of the path in the place).
pub trait LocalSink {
    /// Where the file is saved, in words ("the Downloads folder"), shown on the card.
    fn label(&self) -> String;
    /// How many bytes of `name` are already there from an earlier try (0 when none).
    fn held(&mut self, name: &str) -> Result<u64, String>;
    /// Put `bytes` at `offset` (always the end of what is held).
    fn append(&mut self, name: &str, offset: u64, bytes: &[u8]) -> Result<(), String>;
    /// The last byte arrived: the file is whole. The sentence says where it is.
    fn finish(&mut self, name: &str) -> Result<String, String>;
    /// Throw away what is held (a file that did not arrive intact).
    fn discard(&mut self, name: &str);
    /// F-SDK-9950e: the person said yes to saving `name` (`size` bytes) here, before the first piece. A sink whose host asks again (the core's card) relays the yes; an `Err` sentence stops the download.
    fn allow(&mut self, _name: &str, _size: u64) -> Result<(), String> {
        Ok(())
    }
}

/// One download in progress.
pub struct Download {
    pub place: String,
    pub path: String,
    pub name: String,
    size: u64,
    done: u64,
    session: Option<String>,
}

impl Download {
    pub fn new(place: &str, path: &str, size: u64, held: u64) -> Download {
        Download { place: place.into(), path: path.into(), name: path.rsplit('/').next().unwrap_or(path).to_string(), size, done: held.min(size), session: None }
    }

    /// (bytes held, bytes in all)
    pub fn progress(&self) -> (u64, u64) {
        (self.done, self.size)
    }

    /// One range. `Ok(Some(words))` when the file is whole, `Ok(None)` to go on, `Err(sentence)` when it stopped (what arrived stays in the sink).
    pub fn step(&mut self, places: &mut Places, sink: &mut dyn LocalSink) -> Result<Option<String>, String> {
        let r = self.step_inner(places, sink);
        if let Err(e) = &r {
            if e.contains("did not arrive intact") {
                sink.discard(&self.name);
            }
        }
        r
    }

    fn step_inner(&mut self, places: &mut Places, sink: &mut dyn LocalSink) -> Result<Option<String>, String> {
        let place = places.ready(&self.place).map_err(|e| e.sentence())?;
        if self.session.is_none() {
            let o = place.read_open(&self.path, self.done).map_err(|e| match e {
                PlaceError::Unavailable => "This place reads only small files: it cannot be downloaded in pieces.".to_string(),
                other => other.sentence(),
            })?;
            self.size = o.size;
            self.session = Some(o.session);
        }
        if self.done >= self.size {
            // an empty file, or one that was whole already: nothing to read, the sink makes it whole
            self.session = None;
            return sink.finish(&self.name).map(Some);
        }
        let session = self.session.clone().expect("opened above");
        let want = (self.size - self.done).min(RANGE_BYTES as u64) as usize;
        let bytes = match place.read_range(&session, self.done, want) {
            Ok(b) => b,
            Err(PlaceError::WrongOffset(_)) => {
                // the place and the app disagree about where the read is: open it again at what the sink holds
                self.session = None;
                return Ok(None);
            }
            Err(e) => {
                self.session = None;
                return Err(e.sentence());
            }
        };
        if bytes.is_empty() {
            self.session = None;
            return Err("The place sent nothing more.".into());
        }
        sink.append(&self.name, self.done, &bytes)?;
        self.done += bytes.len() as u64;
        if self.done >= self.size {
            self.session = None;
            return sink.finish(&self.name).map(Some);
        }
        Ok(None)
    }
}

#[derive(Default)]
struct SinkInner {
    files: BTreeMap<String, Vec<u8>>,
    appends: Vec<(String, usize)>,
    finished: Vec<String>,
    /// Fail every append after this many good ones, with this sentence.
    fail: Option<(usize, String)>,
    good: usize,
    allowed: Vec<(String, u64)>,
    refuse: Option<String>,
}

/// A made-up sink in memory: keeps what is appended, can hold bytes from an earlier try and can fail on purpose. A clone is another handle on the same files.
#[derive(Clone)]
pub struct MemSink {
    label: String,
    inner: Rc<RefCell<SinkInner>>,
}

impl MemSink {
    pub fn new(label: &str) -> MemSink {
        MemSink { label: label.into(), inner: Rc::default() }
    }
    /// Bytes of `name` that an earlier try left.
    pub fn preload(&self, name: &str, bytes: &[u8]) {
        self.inner.borrow_mut().files.insert(name.into(), bytes.to_vec());
    }
    /// After `good` good appends every append fails with `why` (`usize::MAX` stops the failing).
    pub fn fail_after(&self, good: usize, why: &str) {
        let mut i = self.inner.borrow_mut();
        i.good = 0;
        i.fail = (good != usize::MAX).then(|| (good, why.to_string()));
    }
    pub fn bytes(&self, name: &str) -> Vec<u8> {
        self.inner.borrow().files.get(name).cloned().unwrap_or_default()
    }
    /// `(name, length)` of every good append, in order.
    pub fn appends(&self) -> Vec<(String, usize)> {
        self.inner.borrow().appends.clone()
    }
    /// `(name, size)` of every yes the sink was told.
    pub fn allowed(&self) -> Vec<(String, u64)> {
        self.inner.borrow().allowed.clone()
    }
    /// Make `allow` fail with `why`.
    pub fn refuse_allow(&self, why: &str) {
        self.inner.borrow_mut().refuse = Some(why.into());
    }
    pub fn finished(&self) -> Vec<String> {
        self.inner.borrow().finished.clone()
    }
}

impl LocalSink for MemSink {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn held(&mut self, name: &str) -> Result<u64, String> {
        Ok(self.inner.borrow().files.get(name).map_or(0, |b| b.len() as u64))
    }
    fn append(&mut self, name: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        let mut i = self.inner.borrow_mut();
        if let Some((good, why)) = i.fail.clone() {
            if i.good >= good {
                return Err(why);
            }
        }
        let have = i.files.get(name).map_or(0, |b| b.len() as u64);
        if have != offset {
            return Err(format!("The file holds {have} bytes, not {offset}."));
        }
        i.files.entry(name.into()).or_default().extend_from_slice(bytes);
        i.appends.push((name.into(), bytes.len()));
        i.good += 1;
        Ok(())
    }
    fn allow(&mut self, name: &str, size: u64) -> Result<(), String> {
        let mut i = self.inner.borrow_mut();
        if let Some(why) = i.refuse.clone() {
            return Err(why);
        }
        i.allowed.push((name.into(), size));
        Ok(())
    }
    fn finish(&mut self, name: &str) -> Result<String, String> {
        let mut i = self.inner.borrow_mut();
        i.files.entry(name.into()).or_default();
        i.finished.push(name.into());
        Ok(format!("Saved {name} in {}.", self.label))
    }
    fn discard(&mut self, name: &str) {
        self.inner.borrow_mut().files.remove(name);
    }
}

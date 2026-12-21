//! A playback device of the kernel, opened and written by IYAKKI itself: `/dev/snd/pcmC<card>D<device>p` with the kernel's own
//! calls (hardware parameters, prepare, blocking writes). No sound library is linked; the permanent audio player
//! (`docs/development/AUDIO-PLAYER-DESIGN.md`) is its only user, through the agent's `mixer::pcm::DeviceSink`.
//!
//! The pure part (the parameter block, the choice of format and channel count, the call numbers) builds and is tested on every
//! host; the part that opens the device is Linux on a 64-bit machine only.

/// Sample formats in the order the player prefers them (the kernel's numbers).
pub const FORMAT_S16_LE: u32 = 2;
pub const FORMAT_S24_LE: u32 = 6;
pub const FORMAT_S32_LE: u32 = 10;
pub const FORMAT_S24_3LE: u32 = 32;

/// How a 16-bit sample is laid out for the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmFormat {
    /// Two bytes.
    S16,
    /// Four bytes, the sample in the top bits.
    S32,
    /// Four bytes, the sample in the low 24 bits.
    S24In32,
    /// Three bytes.
    S24Packed,
}

impl PcmFormat {
    pub fn kernel(self) -> u32 {
        match self {
            PcmFormat::S16 => FORMAT_S16_LE,
            PcmFormat::S32 => FORMAT_S32_LE,
            PcmFormat::S24In32 => FORMAT_S24_LE,
            PcmFormat::S24Packed => FORMAT_S24_3LE,
        }
    }
    pub fn bytes(self) -> usize {
        match self {
            PcmFormat::S16 => 2,
            PcmFormat::S24Packed => 3,
            PcmFormat::S32 | PcmFormat::S24In32 => 4,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PcmFormat::S16 => "S16_LE",
            PcmFormat::S32 => "S32_LE",
            PcmFormat::S24In32 => "S24_LE",
            PcmFormat::S24Packed => "S24_3LE",
        }
    }
    /// The first format of the player's order that the card offers (`offered(kernel number)`). S32 before S24: the Apple CS8409
    /// codec offers both, and its S24_LE as the sound library's `plug` used it was 48 dB quiet.
    pub fn pick(offered: &dyn Fn(u32) -> bool) -> Option<PcmFormat> {
        [PcmFormat::S16, PcmFormat::S32, PcmFormat::S24In32, PcmFormat::S24Packed].into_iter().find(|f| offered(f.kernel()))
    }
}

/// The channel count to open with for stereo sound on a card that takes `min..=max` channels: two when it can, else the
/// fewest it takes (a T2 Mac's four: the player fans stereo out), else one (the player folds).
pub fn pick_channels(min: u32, max: u32) -> u32 {
    if min <= 2 && max >= 2 {
        2
    } else if min > 2 {
        min
    } else {
        max.max(1)
    }
}

/// `(card, device)` of a hardware device name (`plughw:0,3`, `hw:1`, `hw:CARD=0,DEV=3`); `None` for a name that is not a
/// numbered kernel card (a Bluetooth sink, a sound server, a named card).
pub fn card_device(name: &str) -> Option<(u32, u32)> {
    let rest = name.strip_prefix("plughw:").or_else(|| name.strip_prefix("hw:"))?;
    let mut it = rest.split(',');
    let card = it.next()?.trim();
    let card = card.strip_prefix("CARD=").unwrap_or(card).parse::<u32>().ok()?;
    let dev = match it.next() {
        None => 0,
        Some(d) => {
            let d = d.trim();
            d.strip_prefix("DEV=").unwrap_or(d).parse::<u32>().ok()?
        }
    };
    (card < 32 && dev < 64).then_some((card, dev))
}

/// The device file of a playback device.
pub fn device_path(card: u32, device: u32) -> String {
    format!("/dev/snd/pcmC{card}D{device}p")
}

/// What the player asks of the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Want {
    pub rate: u32,
    /// Frames per period and per buffer; the device may answer with others (a T2 Mac's periods are its own).
    pub period_frames: u32,
    pub buffer_frames: u32,
}

/// What the device was opened with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Got {
    pub format: PcmFormat,
    pub channels: u32,
    pub rate: u32,
    pub period_frames: u32,
    pub buffer_frames: u32,
}

/// Why a write did not go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteError {
    /// The card ran dry (or was suspended): prepare it and write again.
    Underrun,
    /// The device is gone or refuses: the text says why.
    Failed(String),
}

// ---------------------------------------------------------------------------------------------- the kernel's parameter block

const MASK_ACCESS: usize = 0;
const MASK_FORMAT: usize = 1;
const IV_CHANNELS: usize = 10 - 8;
const IV_RATE: usize = 11 - 8;
const IV_PERIOD_SIZE: usize = 13 - 8;
const IV_BUFFER_SIZE: usize = 17 - 8;
const ACCESS_RW_INTERLEAVED: u32 = 3;
const IV_INTEGER: u32 = 1 << 2;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Mask {
    pub bits: [u32; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Interval {
    pub min: u32,
    pub max: u32,
    pub flags: u32,
}

/// `struct snd_pcm_hw_params` of a 64-bit kernel (608 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HwParams {
    pub flags: u32,
    pub masks: [Mask; 3],
    mres: [Mask; 5],
    pub intervals: [Interval; 12],
    ires: [Interval; 9],
    pub rmask: u32,
    pub cmask: u32,
    pub info: u32,
    pub msbits: u32,
    pub rate_num: u32,
    pub rate_den: u32,
    pub fifo_size: u64,
    reserved: [u8; 64],
}

impl HwParams {
    /// Everything allowed: the kernel narrows it (refine) or picks (params).
    pub fn any() -> HwParams {
        let all = Mask { bits: [u32::MAX; 8] };
        let open = Interval { min: 0, max: u32::MAX, flags: 0 };
        let mut p = HwParams { flags: 0, masks: [all; 3], mres: [all; 5], intervals: [open; 12], ires: [open; 9], rmask: u32::MAX, cmask: 0, info: u32::MAX, msbits: 0, rate_num: 0, rate_den: 0, fifo_size: 0, reserved: [0; 64] };
        p.only(MASK_ACCESS, ACCESS_RW_INTERLEAVED);
        p
    }
    fn only(&mut self, mask: usize, bit: u32) {
        self.masks[mask].bits = [0; 8];
        self.masks[mask].bits[(bit / 32) as usize] = 1 << (bit % 32);
    }
    fn exact(&mut self, iv: usize, v: u32) {
        self.intervals[iv] = Interval { min: v, max: v, flags: IV_INTEGER };
    }
    pub fn offers_format(&self, kernel: u32) -> bool {
        self.masks[MASK_FORMAT].bits[(kernel / 32) as usize] & (1 << (kernel % 32)) != 0
    }
    pub fn channels(&self) -> (u32, u32) {
        (self.intervals[IV_CHANNELS].min, self.intervals[IV_CHANNELS].max)
    }
    pub fn period_frames(&self) -> u32 {
        self.intervals[IV_PERIOD_SIZE].min
    }
    pub fn buffer_frames(&self) -> u32 {
        self.intervals[IV_BUFFER_SIZE].min
    }
    /// The block that asks for exactly this format, channel count and rate; `sizes`: the period and buffer too (None leaves them to
    /// the device).
    pub fn asking(format: PcmFormat, channels: u32, rate: u32, sizes: Option<(u32, u32)>) -> HwParams {
        let mut p = HwParams::any();
        p.only(MASK_FORMAT, format.kernel());
        p.exact(IV_CHANNELS, channels);
        p.exact(IV_RATE, rate);
        if let Some((period, buffer)) = sizes {
            p.exact(IV_PERIOD_SIZE, period);
            p.exact(IV_BUFFER_SIZE, buffer);
        }
        p
    }
}

/// The kernel's call numbers (`_IOWR('A', 0x10, hw_params)` and so on) for a 64-bit machine.
pub const IOCTL_HW_REFINE: u64 = 0xC260_4110;
pub const IOCTL_HW_PARAMS: u64 = 0xC260_4111;
pub const IOCTL_PREPARE: u64 = 0x4140;
pub const IOCTL_DROP: u64 = 0x4143;
pub const IOCTL_DRAIN: u64 = 0x4144;

// ---------------------------------------------------------------------------------------------- the device itself

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod os {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    /// An open playback device. Dropping it closes it (what it still holds is thrown away).
    pub struct KernelPcm {
        fd: OwnedFd,
        got: Got,
    }

    fn errno_text(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    fn ioctl(fd: i32, nr: u64, p: *mut HwParams) -> bool {
        // SAFETY: `fd` is our open PCM device; `p` is null (calls without an argument) or points at a parameter block of the size the call number carries.
        unsafe { libc::ioctl(fd, nr as _, p) == 0 }
    }

    impl KernelPcm {
        /// Open the playback device of `card`/`device` for 16-bit stereo sound at `want.rate`, in the best format and channel count the
        /// card takes. A device another program holds answers at once ("busy"), it is not waited for.
        pub fn open(card: u32, device: u32, want: Want) -> Result<KernelPcm, String> {
            let path = std::ffi::CString::new(device_path(card, device)).map_err(|e| e.to_string())?;
            // SAFETY: a plain open of a device file with a valid C string; the result is checked.
            let raw = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            if raw < 0 {
                return Err(errno_text(&format!("cannot open the sound device {card},{device}")));
            }
            // SAFETY: `raw` is a descriptor we just opened and own.
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            // writes block from here on: the card's clock paces the player
            // SAFETY: fcntl on our own descriptor.
            unsafe {
                let fl = libc::fcntl(raw, libc::F_GETFL);
                if fl < 0 || libc::fcntl(raw, libc::F_SETFL, fl & !libc::O_NONBLOCK) < 0 {
                    return Err(errno_text("cannot make the sound device blocking"));
                }
            }
            let mut offer = HwParams::any();
            if !ioctl(raw, IOCTL_HW_REFINE, &mut offer) {
                return Err(errno_text("the sound device did not say what it takes"));
            }
            let format = PcmFormat::pick(&|k| offer.offers_format(k)).ok_or("the sound device takes none of S16_LE, S32_LE, S24_LE, S24_3LE")?;
            let (cmin, cmax) = offer.channels();
            let channels = pick_channels(cmin, cmax);
            // the sizes asked for first; a device with its own periods (a T2 Mac) gets to choose
            let mut last = String::new();
            for sizes in [Some((want.period_frames, want.buffer_frames)), None] {
                let mut p = HwParams::asking(format, channels, want.rate, sizes);
                if ioctl(raw, IOCTL_HW_PARAMS, &mut p) {
                    if !ioctl(raw, IOCTL_PREPARE, std::ptr::null_mut()) {
                        return Err(errno_text("the sound device could not be prepared"));
                    }
                    let got = Got { format, channels, rate: want.rate, period_frames: p.period_frames(), buffer_frames: p.buffer_frames() };
                    return Ok(KernelPcm { fd, got });
                }
                last = errno_text(&format!("the sound device refused {} {} ch {} Hz", format.name(), channels, want.rate));
            }
            Err(last)
        }

        pub fn got(&self) -> Got {
            self.got
        }

        /// Write whole frames in the device's format. Blocks while the card's buffer is full: this is the player's only wait.
        pub fn write(&mut self, mut bytes: &[u8]) -> Result<(), WriteError> {
            while !bytes.is_empty() {
                // SAFETY: a write of `bytes` to our own descriptor.
                let n = unsafe { libc::write(self.fd.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
                if n > 0 {
                    bytes = &bytes[n as usize..];
                    continue;
                }
                let e = std::io::Error::last_os_error();
                match e.raw_os_error() {
                    Some(libc::EINTR) => continue,
                    Some(libc::EPIPE) | Some(libc::ESTRPIPE) => return Err(WriteError::Underrun),
                    _ => return Err(WriteError::Failed(format!("the sound device stopped: {e}"))),
                }
            }
            Ok(())
        }

        /// After an underrun: ready for sound again.
        pub fn prepare(&mut self) -> Result<(), String> {
            if ioctl(self.fd.as_raw_fd(), IOCTL_PREPARE, std::ptr::null_mut()) { Ok(()) } else { Err(errno_text("the sound device could not be prepared")) }
        }

        /// Play out what the card holds (blocks for at most its buffer), then stop.
        pub fn drain(&mut self) {
            let _ = ioctl(self.fd.as_raw_fd(), IOCTL_DRAIN, std::ptr::null_mut());
        }

        /// Stop now and throw away what the card holds.
        pub fn drop_now(&mut self) {
            let _ = ioctl(self.fd.as_raw_fd(), IOCTL_DROP, std::ptr::null_mut());
        }
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
pub use os::KernelPcm;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameter_block_has_the_kernels_layout_and_the_call_numbers_carry_its_size() {
        assert_eq!(std::mem::size_of::<Mask>(), 32);
        assert_eq!(std::mem::size_of::<Interval>(), 12);
        assert_eq!(std::mem::size_of::<HwParams>(), 608);
        assert_eq!(std::mem::offset_of!(HwParams, intervals), 4 + 8 * 32);
        assert_eq!(std::mem::offset_of!(HwParams, rmask), 512);
        assert_eq!(std::mem::offset_of!(HwParams, fifo_size), 536);
        // _IOC(read|write, 'A', nr, size)
        let iowr = |nr: u64| (3u64 << 30) | (608 << 16) | ((b'A' as u64) << 8) | nr;
        assert_eq!(IOCTL_HW_REFINE, iowr(0x10));
        assert_eq!(IOCTL_HW_PARAMS, iowr(0x11));
        assert_eq!((IOCTL_PREPARE, IOCTL_DROP, IOCTL_DRAIN), (((b'A' as u64) << 8) | 0x40, ((b'A' as u64) << 8) | 0x43, ((b'A' as u64) << 8) | 0x44));
    }

    #[test]
    fn the_block_asks_for_exactly_one_format_and_interleaved_writes() {
        let p = HwParams::asking(PcmFormat::S32, 4, 48_000, Some((960, 9600)));
        assert!(p.offers_format(FORMAT_S32_LE) && !p.offers_format(FORMAT_S16_LE) && !p.offers_format(FORMAT_S24_3LE));
        assert_eq!(p.masks[MASK_ACCESS].bits[0], 1 << ACCESS_RW_INTERLEAVED);
        assert_eq!(p.channels(), (4, 4));
        assert_eq!((p.intervals[IV_RATE].min, p.intervals[IV_RATE].max), (48_000, 48_000));
        assert_eq!((p.period_frames(), p.buffer_frames()), (960, 9600));
        let free = HwParams::asking(PcmFormat::S24Packed, 2, 48_000, None);
        assert!(free.offers_format(FORMAT_S24_3LE));
        assert_eq!((free.intervals[IV_PERIOD_SIZE].min, free.intervals[IV_PERIOD_SIZE].max), (0, u32::MAX), "the device chooses its period");
    }

    #[test]
    fn the_format_order_keeps_the_apple_codec_loud_and_channels_follow_the_card() {
        // an ordinary card: 16-bit
        assert_eq!(PcmFormat::pick(&|k| k == FORMAT_S16_LE || k == FORMAT_S32_LE), Some(PcmFormat::S16));
        // the Apple CS8409 codec offers S24_LE and S32_LE: S32 (the sample in the top bits), never the quiet S24
        assert_eq!(PcmFormat::pick(&|k| k == FORMAT_S24_LE || k == FORMAT_S32_LE), Some(PcmFormat::S32));
        assert_eq!(PcmFormat::pick(&|k| k == FORMAT_S24_LE), Some(PcmFormat::S24In32));
        assert_eq!(PcmFormat::pick(&|k| k == FORMAT_S24_3LE), Some(PcmFormat::S24Packed));
        assert_eq!(PcmFormat::pick(&|k| k == 14), None, "float only: the fallback plays");
        assert_eq!((pick_channels(2, 8), pick_channels(1, 2), pick_channels(4, 4), pick_channels(1, 1), pick_channels(6, 8)), (2, 2, 4, 1, 6));
    }

    #[test]
    fn a_device_name_gives_its_card_and_device_or_nothing() {
        assert_eq!(card_device("plughw:0,3"), Some((0, 3)));
        assert_eq!(card_device("hw:1"), Some((1, 0)));
        assert_eq!(card_device("hw:CARD=2,DEV=7"), Some((2, 7)));
        for other in ["iyakki", "default", "bluealsa", "plughw:PCH,0", "hw:99,0", "plughw:0,x", ""] {
            assert_eq!(card_device(other), None, "{other}");
        }
        assert_eq!(device_path(0, 3), "/dev/snd/pcmC0D3p");
    }
}

//! F-SDK-2464: the USB attach card. When a USB drive with a usable file system is plugged in (and it is not the system drive, and it was
//! not announced already), the Disks app offers a card with three choices: Mount and open in Files (read only first, the main button),
//! Mount only (read only, no window), or Ignore. An encrypted drive gets a card that offers only Ignore and says to unlock it in Disks.
//! The card and its answers are plans: nothing here mounts or writes. The screen turns a chosen answer into a Mount job, and the job
//! asks the person again as every other mount does. An unplug gets one plain sentence: it says whether something was open on the drive.
//! Pure functions over the [`Disk`] of the core's snapshot, so the rules are tested with made-up drives (`usb_tests.rs`).
//! HOW to remove: delete this file, `usb_tests.rs` and the `pub mod usb;` and `mod usb_tests;` lines in `lib.rs`.

use iyakki_ui_sdk::disks::{human_bytes, Disk, Fs, Transport};

/// The choices on an attach card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachChoice {
    /// Mount read only and open the drive in Files (the main button).
    MountAndOpen,
    /// Mount read only, no window.
    MountOnly,
    /// Do nothing; the drive is not announced again for this attach.
    Ignore,
}

/// The card: what the person sees for a new USB drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachCard {
    /// The device name (`sdb`), the key the card is remembered by.
    pub disk: String,
    /// What the person calls the drive ("SanDisk Ultra").
    pub title: String,
    /// The size and the file system in plain words.
    pub line: String,
    /// The choices offered (an encrypted drive offers only Ignore).
    pub choices: Vec<AttachChoice>,
}

/// What a chosen answer means: a mount plan (the screen asks the person and starts the job) or nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachAnswer {
    Mount { part: String, read_only: bool, open_in_files: bool },
    Nothing,
}

/// A partition the card can use: a file system that holds files (not blank, not swap, not unknown).
fn usable(p: &iyakki_ui_sdk::disks::Part) -> bool {
    !matches!(p.fs, Fs::Empty | Fs::Unknown | Fs::Swap)
}

/// Whether a partition is encrypted (its contents need a password first).
fn encrypted(p: &iyakki_ui_sdk::disks::Part) -> bool {
    matches!(p.fs, Fs::Luks | Fs::BitLocker)
}

/// The card for `d`, or `None` when the drive gets no card: not USB, the system drive, already announced (`announced` holds the
/// device names already shown for this attach), or no partition with a file system the person can use.
pub fn attach_card(d: &Disk, announced: &[String]) -> Option<AttachCard> {
    if d.transport != Transport::Usb || d.system || announced.iter().any(|n| n == &d.name) {
        return None;
    }
    let parts: Vec<_> = d.parts.iter().filter(|p| usable(p)).collect();
    let first = parts.first()?;
    let plain = parts.iter().find(|p| !encrypted(p));
    let (line, choices) = match plain {
        Some(p) => (format!("{} · {}", human_bytes(d.size_bytes), p.fs.name()), vec![AttachChoice::MountAndOpen, AttachChoice::MountOnly, AttachChoice::Ignore]),
        None => (format!("{} · {} · encrypted", human_bytes(d.size_bytes), first.fs.name()), vec![AttachChoice::Ignore]),
    };
    Some(AttachCard { disk: d.name.clone(), title: d.title(), line, choices })
}

/// The answer to a chosen button. A choice the card does not offer is refused with a sentence. Mounts are always read only here.
pub fn answer(card: &AttachCard, d: &Disk, choice: AttachChoice) -> Result<AttachAnswer, String> {
    if !card.choices.contains(&choice) {
        return Err(format!("{} cannot be opened that way; unlock it in Disks first", card.title));
    }
    match choice {
        AttachChoice::Ignore => Ok(AttachAnswer::Nothing),
        AttachChoice::MountAndOpen | AttachChoice::MountOnly => {
            let part = d.parts.iter().find(|p| usable(p) && !encrypted(p)).ok_or_else(|| format!("{} has nothing to open", card.title))?;
            Ok(AttachAnswer::Mount { part: part.name.clone(), read_only: true, open_in_files: choice == AttachChoice::MountAndOpen })
        }
    }
}

/// The one sentence said when a USB drive is unplugged. `was_open` is whether one of its partitions was mounted (open) at the time.
pub fn unplug_sentence(d: &Disk, was_open: bool) -> String {
    if was_open {
        format!("{} was unplugged while it was open. Its files were closed, so nothing on it was left half written.", d.title())
    } else {
        format!("{} was unplugged. Nothing was open on it.", d.title())
    }
}

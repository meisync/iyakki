//! A small read-only look into the firmware's ACPI tables for ONE device: which objects and methods its `Device` block declares and
//! which GPIO and I2C connections its resource buffers name (`iyakki dev touch probe`, KI-4045).
//!
//! Why: a touch panel that answers on its bus but never signals may need a line the kernel does not drive (a reset or enable GPIO the
//! firmware lists as `GpioIo`, a `_RST` or `_PS0` method). The kernel's sysfs shows none of that; the tables do. This is NOT an AML
//! interpreter: it finds the `Device` block by its name, then looks for the byte patterns of `Name`, `Method` and of the GPIO and I2C
//! resource descriptors inside it. A pattern can be found by chance in other data, so the result is a list of what is *seen*, for a person
//! to read, never something the system acts on. Nothing is written and no method is run.

use serde::Serialize;

/// What was seen in one `Device` block.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DeviceFacts {
    /// The table (`DSDT`, `SSDT7`) and where in it the block starts, and its length in bytes.
    pub table: String,
    pub offset: usize,
    pub bytes: usize,
    /// The block sits in a scope or device with the wanted parent name (`I2C3`): this is the device asked for, not a namesake.
    pub parent_matches: bool,
    /// Names of the `Name` objects and of the methods, as declared (`_HID`, `_CRS`, `_DSM`, `_PS0`, ...).
    pub names: Vec<String>,
    pub methods: Vec<String>,
    /// The connections its resource buffers name, in plain words.
    pub connections: Vec<String>,
}

fn seg_ok(b: &[u8]) -> bool {
    b.len() == 4 && (b[0] == b'_' || b[0].is_ascii_uppercase()) && b[1..].iter().all(|c| *c == b'_' || c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A package length at `d[i..]`: (the length it states, counted from `i`; how many bytes the length itself takes).
fn pkg_len(d: &[u8], i: usize) -> Option<(usize, usize)> {
    let b0 = *d.get(i)? as usize;
    let extra = b0 >> 6;
    if extra == 0 {
        return Some((b0 & 0x3F, 1));
    }
    let mut len = b0 & 0x0F;
    for k in 0..extra {
        len |= (*d.get(i + 1 + k)? as usize) << (4 + 8 * k);
    }
    Some((len, 1 + extra))
}

/// A name string at `d[i..]` (root and parent prefixes, one, two or several segments): (its last segment, bytes taken).
fn name_string(d: &[u8], mut i: usize) -> Option<(String, usize)> {
    let start = i;
    while matches!(d.get(i), Some(b'\\') | Some(b'^')) {
        i += 1;
    }
    let count = match d.get(i)? {
        0x2E => {
            i += 1;
            2
        }
        0x2F => {
            i += 2;
            *d.get(i - 1)? as usize
        }
        _ => 1,
    };
    if count == 0 || i + 4 * count > d.len() {
        return None;
    }
    let last = &d[i + 4 * (count - 1)..i + 4 * count];
    (0..count).all(|k| seg_ok(&d[i + 4 * k..i + 4 * k + 4])).then(|| (String::from_utf8_lossy(last).into_owned(), i + 4 * count - start))
}

/// A block opened by `op` (one or two bytes) at `i`: (the name's last segment, the end of the block).
fn block(d: &[u8], i: usize, op: &[u8]) -> Option<(String, usize)> {
    if !d[i..].starts_with(op) {
        return None;
    }
    let at = i + op.len();
    let (len, n) = pkg_len(d, at)?;
    let (name, _) = name_string(d, at + n)?;
    (len > n && at + len <= d.len()).then_some((name, at + len))
}

fn le16(d: &[u8], i: usize) -> Option<usize> {
    Some(*d.get(i)? as usize | (*d.get(i + 1)? as usize) << 8)
}

fn c_string(d: &[u8], i: usize) -> String {
    let end = d[i.min(d.len())..].iter().position(|b| *b == 0).map_or(d.len(), |n| i + n);
    String::from_utf8_lossy(&d[i.min(d.len())..end]).chars().filter(|c| c.is_ascii_graphic()).collect()
}

/// The GPIO connection descriptor at `d[i..]` in words, if these bytes are one.
fn gpio_words(d: &[u8], i: usize) -> Option<String> {
    if d.get(i) != Some(&0x8C) || !matches!(d.get(i + 3), Some(1 | 2)) {
        return None;
    }
    let len = le16(d, i + 1)? + 3;
    let kind = *d.get(i + 4)?;
    let (flags, pins, source) = (le16(d, i + 7)?, le16(d, i + 14)?, le16(d, i + 17)?);
    if kind > 1 || len < 23 || i + len > d.len() || pins < 23 || source < pins + 2 || source >= len {
        return None;
    }
    let pin_list: Vec<String> = (pins..source).step_by(2).filter_map(|p| le16(d, i + p)).map(|p| p.to_string()).collect();
    let name = c_string(d, i + source);
    Some(if kind == 0 {
        let mode = if flags & 1 == 1 { "edge" } else { "level" };
        let pol = match (flags >> 1) & 3 {
            0 => "active high",
            1 => "active low",
            _ => "both edges",
        };
        format!("GpioInt pin {} of {name}: {mode}, {pol}{}{}", pin_list.join(","), if flags & 8 != 0 { ", shared" } else { "" }, if flags & 16 != 0 { ", can wake" } else { "" })
    } else {
        let dir = match flags & 3 {
            1 => "input only",
            2 => "output only",
            _ => "input or output",
        };
        format!("GpioIo pin {} of {name}: {dir} (a line the firmware expects the system or its own methods to drive: a reset or enable line)", pin_list.join(","))
    })
}

/// The I2C serial bus descriptor at `d[i..]` in words, if these bytes are one.
fn i2c_words(d: &[u8], i: usize) -> Option<String> {
    if d.get(i) != Some(&0x8E) || !matches!(d.get(i + 3), Some(1 | 2)) || d.get(i + 5) != Some(&1) {
        return None;
    }
    let len = le16(d, i + 1)? + 3;
    let data = le16(d, i + 10)?;
    if len < 19 || i + len > d.len() || data < 6 || 12 + data >= len {
        return None;
    }
    let speed = (0..4).fold(0u32, |a, k| a | (d[i + 12 + k] as u32) << (8 * k));
    let addr = le16(d, i + 16)?;
    Some(format!("I2C address 0x{addr:02x} at {} kHz on {}", speed / 1000, c_string(d, i + 12 + data)))
}

/// Every `Device` block named `name` in `table`, with what is seen inside. `parent` is the name of the scope or device it should sit in.
pub fn devices_named(table: &str, d: &[u8], name: &str, parent: &str) -> Vec<DeviceFacts> {
    let mut out = Vec::new();
    for i in 0..d.len().saturating_sub(8) {
        let Some((n, end)) = block(d, i, &[0x5B, 0x82]) else { continue };
        if n != name {
            continue;
        }
        // a scope (0x10) or a device (0x5B 0x82) with the parent's name that holds this block
        let parent_matches = (0..i).any(|j| [&[0x10u8][..], &[0x5B, 0x82][..]].iter().any(|op| block(d, j, op).is_some_and(|(pn, pe)| pn == parent && pe >= end)));
        let body = &d[i..end];
        let mut f = DeviceFacts { table: table.to_string(), offset: i, bytes: body.len(), parent_matches, ..Default::default() };
        // after the block's own opcode, length and name (a length byte can look like an opcode)
        let head = 2 + pkg_len(d, i + 2).map_or(1, |x| x.1);
        let start = head + name_string(d, i + head).map_or(4, |x| x.1);
        for k in start..body.len().saturating_sub(5) {
            // (a method's one-byte length can be 0x08 too: the byte after a method opcode is not a Name)
            if body[k] == 0x08 && body[k - 1] != 0x14 && seg_ok(&body[k + 1..k + 5]) {
                let s = String::from_utf8_lossy(&body[k + 1..k + 5]).into_owned();
                if !f.names.contains(&s) {
                    f.names.push(s);
                }
            }
            if let Some((m, _)) = block(body, k, &[0x14]) {
                if !f.methods.contains(&m) {
                    f.methods.push(m);
                }
            }
            if let Some(w) = gpio_words(body, k).or_else(|| i2c_words(body, k)) {
                if !f.connections.contains(&w) {
                    f.connections.push(w);
                }
            }
        }
        out.push(f);
    }
    // the device asked for, not its namesakes, when the parent tells them apart
    if out.iter().any(|f| f.parent_matches) {
        out.retain(|f| f.parent_matches);
    }
    out
}

/// The lines of the report for the device at `path` (`\_SB_.PC00.I2C3.TPL1`) in the tables given as (name, bytes).
pub fn lines(path: &str, tables: &[(String, Vec<u8>)]) -> Vec<String> {
    let segs: Vec<&str> = path.trim_start_matches('\\').split('.').collect();
    let (Some(name), parent) = (segs.last().filter(|s| s.len() == 4), if segs.len() >= 2 { segs[segs.len() - 2] } else { "" }) else {
        return vec![format!("ACPI {path}: not a device path")];
    };
    let mut found: Vec<DeviceFacts> = tables.iter().flat_map(|(t, d)| devices_named(t, d, name, parent)).collect();
    if found.iter().any(|f| f.parent_matches) {
        found.retain(|f| f.parent_matches); // across the tables too
    }
    if found.is_empty() {
        return vec![format!("ACPI {path}: no Device block named {name} seen in {} table(s)", tables.len())];
    }
    let mut out = Vec::new();
    for f in &found {
        out.push(format!("ACPI {path}: Device block in {} at 0x{:x} ({} bytes){}", f.table, f.offset, f.bytes, if f.parent_matches { "" } else { " (a block of this name; its parent could not be matched)" }));
        out.push(format!("  objects: {}", if f.names.is_empty() { "none seen".into() } else { f.names.join(" ") }));
        out.push(format!("  methods: {}", if f.methods.is_empty() { "none seen".into() } else { f.methods.join(" ") }));
        for c in &f.connections {
            out.push(format!("  {c}"));
        }
        let power: Vec<&str> = f.methods.iter().chain(f.names.iter()).map(String::as_str).filter(|m| matches!(*m, "_PS0" | "_PS3" | "_PR0" | "_PR3" | "_RST" | "_INI" | "_ON_" | "_OFF")).collect();
        out.push(if power.is_empty() {
            "  no power or reset method (_PS0, _PS3, _PR0, _RST, _INI) is declared in the block".to_string()
        } else {
            format!("  power or reset objects declared: {} (the firmware has a power or reset sequence for this device)", power.join(" "))
        });
    }
    out
}

/// The firmware's tables under `sys` (`/sys/firmware/acpi/tables`: DSDT and the SSDTs), each read whole. Readable by root only.
pub fn read_tables(sys: &std::path::Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let dir = sys.join("firmware/acpi/tables");
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n == "DSDT" || n.starts_with("SSDT")).collect();
    names.sort();
    let mut out = Vec::new();
    for n in names {
        match std::fs::read(dir.join(&n)) {
            Ok(d) => out.push((n, d)),
            Err(e) => return Err(format!("{}: {e}", dir.join(&n).display())),
        }
    }
    Ok(out)
}

/// The kernel's own lists of the machine's pins, as text: the GPIO lines in use (`gpio`) and every pad of every pin controller with its
/// configuration registers (`pinctrl/<controller>/pins`), from debugfs under `sys` when it is mounted. Read only, each file capped at
/// 2 MB. Two of these snapshots (the panel working, the panel silent) show a pad the firmware or another system sets and Linux does not.
pub fn read_pads(sys: &std::path::Path) -> Result<Vec<(String, String)>, String> {
    const CAP: usize = 2 << 20;
    let dbg = sys.join("kernel/debug");
    let read = |p: &std::path::Path| -> Result<String, String> {
        let mut t = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        t.truncate(CAP);
        Ok(String::from_utf8_lossy(&t).into_owned())
    };
    let mut out = vec![("gpio".to_string(), read(&dbg.join("gpio"))?)];
    let mut ctrls: Vec<String> = std::fs::read_dir(dbg.join("pinctrl")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    ctrls.sort();
    for c in ctrls {
        if let Ok(t) = read(&dbg.join("pinctrl").join(&c).join("pins")) {
            out.push((format!("pinctrl/{c}/pins"), t));
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "acpiscan_tests.rs"]
mod tests;

//! The ACPI look for one device: a made-up table with a touch panel's Device block (KI-4045).

use super::*;

/// `op` + package length + `body` (lengths under 4096).
fn pkg(op: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = op.to_vec();
    let n = body.len() + 1;
    if n < 64 {
        v.push(n as u8);
    } else {
        let n = n + 1;
        v.extend([0x40 | (n & 0x0F) as u8, (n >> 4) as u8]);
    }
    v.extend(body);
    v
}

/// A GPIO connection descriptor: `kind` 0 interrupt, 1 io.
fn gpio(kind: u8, flags: u16, pin: u16, source: &str) -> Vec<u8> {
    let mut v = vec![0x8C, 0, 0, 1, kind, 0, 0, flags as u8, (flags >> 8) as u8, 0, 0, 0, 0, 0, 23, 0, 0, 25, 0, 0, 0, 0, 0];
    v.extend(pin.to_le_bytes());
    v.extend(source.as_bytes());
    v.push(0);
    let len = (v.len() - 3) as u16;
    v[1..3].copy_from_slice(&len.to_le_bytes());
    v
}

fn i2c(addr: u16, hz: u32, source: &str) -> Vec<u8> {
    let mut v = vec![0x8E, 0, 0, 1, 0, 1, 2, 0, 0, 1, 6, 0];
    v.extend(hz.to_le_bytes());
    v.extend(addr.to_le_bytes());
    v.extend(source.as_bytes());
    v.push(0);
    let len = (v.len() - 3) as u16;
    v[1..3].copy_from_slice(&len.to_le_bytes());
    v
}

/// `Device (TPL1) { Name (_HID, "ELAN2513") Name (SBFB, <I2C>) Name (SBFG, <GpioInt>) [Name (SBFR, <GpioIo>)] Method (_STA) Method (_CRS) [Method (_PS0)] }`
fn panel(with_reset: bool) -> Vec<u8> {
    let mut body = b"TPL1".to_vec();
    body.extend([0x08]);
    body.extend(b"_HID");
    body.extend([0x0D]);
    body.extend(b"ELAN2513\0");
    for (name, res) in [("SBFB", i2c(0x10, 400_000, "\\_SB.PC00.I2C3")), ("SBFG", gpio(0, 0x02, 139, "\\_SB.GPI0"))] {
        body.push(0x08);
        body.extend(name.as_bytes());
        body.extend(pkg(&[0x11], &[&[0x0A, res.len() as u8][..], &res].concat()));
    }
    if with_reset {
        let res = gpio(1, 0x02, 77, "\\_SB.GPI0");
        body.push(0x08);
        body.extend(b"SBFR");
        body.extend(pkg(&[0x11], &[&[0x0A, res.len() as u8][..], &res].concat()));
        body.extend(pkg(&[0x14], b"_PS0\x00\x70\x01PWRG"));
    }
    body.extend(pkg(&[0x14], b"_STA\x00\xA4\x0A\x0F"));
    body.extend(pkg(&[0x14], b"_CRS\x00\xA4SBFB"));
    pkg(&[0x5B, 0x82], &body)
}

/// A table: a 36-byte header, `Scope (\_SB.PC00.<parent>) { <device> }`, and some other bytes.
fn table(parent: &str, device: &[u8]) -> Vec<u8> {
    let mut d = vec![0u8; 36];
    let mut scope = vec![b'\\', 0x2F, 3];
    scope.extend(b"_SB_PC00");
    scope.extend(parent.as_bytes());
    scope.extend(device);
    d.extend(pkg(&[0x10], &scope));
    d.extend([0x8C, 0x00, 0x14, 0x08, 0x5B]);
    d
}

#[test]
fn the_device_block_is_found_with_its_objects_methods_and_connections() {
    let d = table("I2C3", &panel(false));
    let f = devices_named("DSDT", &d, "TPL1", "I2C3");
    assert_eq!(f.len(), 1, "{f:?}");
    assert!(f[0].parent_matches);
    assert_eq!(f[0].names, vec!["_HID", "SBFB", "SBFG"]);
    assert_eq!(f[0].methods, vec!["_STA", "_CRS"]);
    assert_eq!(f[0].connections, vec!["I2C address 0x10 at 400 kHz on \\_SB.PC00.I2C3", "GpioInt pin 139 of \\_SB.GPI0: level, active low"]);
    let l = lines("\\_SB_.PC00.I2C3.TPL1", &[("DSDT".to_string(), d)]);
    assert!(l[0].starts_with("ACPI \\_SB_.PC00.I2C3.TPL1: Device block in DSDT at 0x"), "{l:?}");
    assert!(l.iter().any(|x| x == "  methods: _STA _CRS"), "{l:?}");
    assert!(l.last().unwrap().contains("no power or reset method"), "{l:?}");
}

#[test]
fn a_reset_line_and_a_power_method_are_said_in_words() {
    let d = table("I2C3", &panel(true));
    let l = lines("\\_SB_.PC00.I2C3.TPL1", &[("SSDT4".to_string(), d)]);
    assert!(l.iter().any(|x| x.starts_with("  GpioIo pin 77 of \\_SB.GPI0: output only (a line the firmware expects")), "{l:?}");
    assert!(l.last().unwrap().starts_with("  power or reset objects declared: _PS0"), "{l:?}");
}

#[test]
fn a_namesake_under_another_parent_is_left_out_when_the_parent_tells_them_apart() {
    let tables = vec![("DSDT".to_string(), table("I2C1", &panel(true))), ("SSDT2".to_string(), table("I2C3", &panel(false)))];
    let l = lines("\\_SB_.PC00.I2C3.TPL1", &tables);
    assert_eq!(l.iter().filter(|x| x.starts_with("ACPI ")).count(), 1, "{l:?}");
    assert!(l[0].contains("in SSDT2"), "{l:?}");
    // no parent of that name anywhere: every block of the name is shown, and said to be unmatched
    let l = lines("\\_SB_.PC00.I2C5.TPL1", &tables);
    assert_eq!(l.iter().filter(|x| x.contains("its parent could not be matched")).count(), 2, "{l:?}");
}

#[test]
fn nothing_found_and_a_bad_path_are_said_plainly_and_chance_bytes_are_not_a_block() {
    let d = table("I2C3", &panel(false));
    assert_eq!(lines("\\_SB_.PC00.I2C3.TPD0", &[("DSDT".to_string(), d.clone())]), vec!["ACPI \\_SB_.PC00.I2C3.TPD0: no Device block named TPD0 seen in 1 table(s)"]);
    assert_eq!(lines("", &[("DSDT".to_string(), d)]), vec!["ACPI : not a device path"]);
    assert!(devices_named("X", &[0x5B, 0x82, 0xFF, 0xFF, 0xFF, 0xFF, b'T', b'P', b'L', b'1'], "TPL1", "I2C3").is_empty(), "a length past the end is not a block");
    assert_eq!(pkg_len(&[0x48, 0x10], 0), Some((0x108, 2)));
    assert_eq!(pkg_len(&[0x3F], 0), Some((0x3F, 1)));
}

#[test]
fn the_tables_are_read_from_the_firmware_folder_dsdt_and_ssdts_only() {
    let dir = std::env::temp_dir().join(format!("iyakki-acpiscan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let t = dir.join("firmware/acpi/tables");
    std::fs::create_dir_all(&t).unwrap();
    for n in ["DSDT", "SSDT1", "SSDT12", "FACP"] {
        std::fs::write(t.join(n), n.as_bytes()).unwrap();
    }
    let got = read_tables(&dir).unwrap();
    assert_eq!(got.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["DSDT", "SSDT1", "SSDT12"]);
    assert!(read_tables(&dir.join("missing")).unwrap_err().contains("firmware/acpi/tables"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_pads_are_the_gpio_list_and_every_controllers_pins_and_a_missing_debugfs_is_an_error() {
    let dir = std::env::temp_dir().join(format!("iyakki-acpiscan-pads-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(read_pads(&dir).unwrap_err().contains("kernel/debug/gpio"));
    let d = dir.join("kernel/debug");
    std::fs::create_dir_all(d.join("pinctrl/INTC1083:00")).unwrap();
    std::fs::create_dir_all(d.join("pinctrl/empty")).unwrap();
    std::fs::write(d.join("gpio"), "gpiochip0: GPIOs 512-974\n").unwrap();
    std::fs::write(d.join("pinctrl/INTC1083:00/pins"), "pin 139 (GPP_E_17) 0x44000102 0x00024027\n").unwrap();
    let got = read_pads(&dir).unwrap();
    assert_eq!(got.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["gpio", "pinctrl/INTC1083:00/pins"]);
    assert!(got[1].1.contains("GPP_E_17"));
    let _ = std::fs::remove_dir_all(&dir);
}

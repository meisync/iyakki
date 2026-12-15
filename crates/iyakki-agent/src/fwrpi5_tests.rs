// The job of the Raspberry Pi 5 Wi-Fi and Bluetooth firmware (fw-rpi5) with a fake world: no network, no device, no vendor file.
// Written before the code (TDD-RULE.md). The real pins are never downloaded here; a table of the same shape with made-up bytes stands in.
use super::*;
use iyakki_shared::fwpack::{accept_in, parse_table, Source};
use iyakki_shared::fwrpi5;

fn tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into())).join(format!("iyakki-fwrpi5job-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn rpi() -> &'static Def {
    def_for_pack("fw-rpi5").unwrap()
}

/// Made-up bytes for the pinned destinations (the names are the real ones; the bytes are not the vendor's).
fn fake_bytes() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("LICENCE.cypress.wifi.copyright", b"the wifi licence text".to_vec()),
        ("LICENCE.cypress.bluetooth.copyright", b"the bluetooth licence text".to_vec()),
        ("brcm/brcmfmac43455-sdio.bin", (0..5000u32).map(|i| (i * 7 % 251) as u8).collect()),
        ("brcm/brcmfmac43455-sdio.clm_blob", (0..300u32).map(|i| (i * 3 % 241) as u8).collect()),
        ("brcm/brcmfmac43455-sdio.txt", (0..200u32).map(|i| (i * 5 % 239) as u8).collect()),
        ("brcm/BCM4345C0.hcd", (0..900u32).map(|i| (i * 11 % 233) as u8).collect()),
    ]
}

const C1: &str = "5d2295b633d94641253e16ba90fc847436fc9d4a";
const C2: &str = "924fde7d1f0613d796e4512ac44ac33e4b91c4e3";

/// A table of the real shape (pack `rpi5`, the two licence texts, the four files, the address of each in the two pinned repositories).
fn fake_table() -> Table {
    let mut s = format!("commit {C1}\nbase https://raw.githubusercontent.com/RPi-Distro/firmware-nonfree/{C1}\npack rpi5\n");
    for (p, b) in fake_bytes() {
        let kind = if p.starts_with("LICENCE") { "doc" } else { "file" };
        s.push_str(&format!("{kind} {} {} {p}\n", b.len(), sha256_hex(&b)));
    }
    let mut t = parse_table(&s).unwrap();
    t.label = "Raspberry Pi firmware".into();
    for (p, _) in fake_bytes() {
        let repo = if p.contains("bluetooth") || p.contains("BCM4345C0") { format!("bluez-firmware/{C2}") } else { format!("firmware-nonfree/{C1}") };
        t.urls.insert(p.to_string(), format!("https://raw.githubusercontent.com/RPi-Distro/{repo}/vendor/{p}"));
    }
    t
}

struct Fake {
    pi5: bool,
    net: Vec<(String, Vec<u8>)>,
    fetched: Vec<String>,
    installed: Vec<(String, String, pack::Pack)>,
    said: Vec<String>,
}

impl Fake {
    fn new() -> Fake {
        let t = fake_table();
        Fake { pi5: true, net: fake_bytes().into_iter().map(|(p, b)| (t.url(p), b)).collect(), fetched: vec![], installed: vec![], said: vec![] }
    }
}

impl Env for Fake {
    fn say(&mut self, l: &str) {
        self.said.push(l.to_string());
    }
    fn hardware_present(&self, _d: &Def) -> bool {
        self.pi5
    }
    fn free_bytes(&self, _d: &Path) -> Option<u64> {
        Some(1 << 30)
    }
    fn data_in_memory(&self) -> bool {
        false
    }
    fn fetch(&mut self, url: &str, _want: u64, dest: &Path) -> Result<(), String> {
        self.fetched.push(url.to_string());
        let (_, b) = self.net.iter().find(|(u, _)| u == url).ok_or(format!("404 {url}"))?;
        std::fs::write(dest, b).map_err(|e| e.to_string())
    }
    fn install(&mut self, def: &Def, version: &str, _s: &str, p: &pack::Pack) -> Result<apply::Report, String> {
        self.installed.push((def.pack_id.into(), version.into(), p.clone()));
        Ok(apply::Report { lines: vec![], cmdline: vec![] })
    }
    fn module_state(&self, _n: &str) -> ModState {
        ModState::Loaded
    }
    fn device_bound(&self, _d: &Def) -> Option<bool> {
        None
    }
    fn now(&self) -> i64 {
        1_800_000_000
    }
}

fn go(env: &mut Fake, data: &Path) -> Result<Outcome, String> {
    run_with(env, &fake_table(), data, rpi(), false, None)
}

#[test]
fn nothing_is_fetched_or_installed_before_the_person_accepts_the_licence_texts() {
    let d = tmp("nolic");
    let mut env = Fake::new();
    let e = go(&mut env, &d).unwrap_err();
    assert!(e.contains("licence was not accepted"), "{e}");
    assert!(env.fetched.is_empty() && env.installed.is_empty());
    assert!(read_outcome(&d, rpi()).unwrap().headline.starts_with("Not done"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn another_board_stops_the_job_before_any_download() {
    let d = tmp("board");
    accept_in(&fake_table(), &d, rpi(), "admin", 1).unwrap();
    let mut env = Fake::new();
    env.pi5 = false;
    let e = go(&mut env, &d).unwrap_err();
    assert!(e.contains("no hardware of this pack"), "{e}");
    assert!(env.fetched.is_empty() && env.installed.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_accepted_run_downloads_the_six_pinned_files_checks_them_and_installs_plain_and_model_named_names() {
    let d = tmp("ok");
    accept_in(&fake_table(), &d, rpi(), "admin", 1).unwrap();
    let mut env = Fake::new();
    let o = go(&mut env, &d).unwrap();
    // every download is one of the pinned addresses, each once
    let t = fake_table();
    let mut want: Vec<String> = fake_bytes().iter().map(|(p, _)| t.url(p)).collect();
    let mut got = env.fetched.clone();
    want.sort();
    got.sort();
    assert_eq!(got, want);
    assert_eq!(env.installed.len(), 1);
    let (id, version, p) = &env.installed[0];
    assert_eq!(id, "fw-rpi5");
    assert!(version.contains("Raspberry Pi firmware"), "{version}");
    let names: Vec<&str> = p.files.iter().map(|f| f.path.as_str()).collect();
    for n in [
        "brcm/brcmfmac43455-sdio.bin",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.bin",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.txt",
        "brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.clm_blob",
        "brcm/BCM4345C0.hcd",
        "brcm/BCM4345C0.raspberrypi,5-model-b.hcd",
        "licences/fw-rpi5/LICENCE.cypress.wifi.copyright",
        "licences/fw-rpi5/LICENCE.cypress.bluetooth.copyright",
    ] {
        assert!(names.contains(&n), "{n} not in {names:?}");
    }
    assert!(p.validate().is_ok());
    // the variant carries exactly the bytes of the plain file
    let by = |n: &str| p.files.iter().find(|f| f.path == n).unwrap().sha256.clone();
    assert_eq!(by("brcm/brcmfmac43455-sdio.bin"), by("brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.bin"));
    // a restart is wanted and said; the job never restarts the machine
    assert!(o.installed && o.reboot_needed, "{o:?}");
    assert!(o.headline.contains("Restart") || o.headline.contains("Reboot"), "{}", o.headline);
    assert_eq!(o.files, 4, "four vendor files (the variants are copies)");
    assert!(env.said.iter().any(|l| l.contains("Raspberry Pi firmware") || l.contains("raspberrypi")));
    assert!(read_outcome(&d, rpi()).unwrap().reboot_needed);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn one_wrong_byte_installs_nothing_and_deletes_the_file() {
    let d = tmp("bad");
    accept_in(&fake_table(), &d, rpi(), "admin", 1).unwrap();
    let mut env = Fake::new();
    let t = fake_table();
    let hcd = t.url("brcm/BCM4345C0.hcd");
    let (_, b) = env.net.iter_mut().find(|(u, _)| *u == hcd).unwrap();
    b[10] ^= 1;
    let e = go(&mut env, &d).unwrap_err();
    assert!(e.contains("sha256") && e.contains("BCM4345C0.hcd") && e.contains("Nothing was installed"), "{e}");
    assert!(env.installed.is_empty());
    assert!(!download_dir(&d, rpi()).join("brcm/BCM4345C0.hcd").exists(), "the bad file is deleted");
    // a shorter answer is refused the same way
    let mut env2 = Fake::new();
    let (_, b2) = env2.net.iter_mut().find(|(u, _)| *u == hcd).unwrap();
    b2.pop();
    let e2 = go(&mut env2, &d).unwrap_err();
    assert!(e2.contains("bytes") && env2.installed.is_empty(), "{e2}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_pack_installed_by_the_job_is_found_and_taken_away_again_with_its_link_gone() {
    let d = tmp("remove");
    let t = fake_table();
    let (fs, _) = apply::Fs::for_data(&d);
    let files: Vec<(String, Vec<u8>)> = fake_bytes().into_iter().filter(|(p, _)| p.starts_with("brcm/")).map(|(p, b)| (p.to_string(), b)).collect();
    let docs = vec![("LICENCE.cypress.wifi.copyright".to_string(), b"l".to_vec())];
    let p = build_pack(&t, rpi(), &fwrpi5::with_variants(files), &docs);
    apply::install_pack(&fs, &iyakki_core_local::driver_packs::run::Dry, "fw-rpi5", "v", "LicenseRef-Cypress-binary-redist", "test", "local", &p).unwrap();
    assert!(installed(&d, rpi()).is_some());
    assert!(fs.fw_root.join("brcm/BCM4345C0.raspberrypi,5-model-b.hcd").exists(), "the model-named variant is linked into the firmware folder");
    remove(&d, rpi()).unwrap();
    assert!(installed(&d, rpi()).is_none());
    assert!(std::fs::symlink_metadata(fs.fw_root.join("brcm/BCM4345C0.hcd")).is_err() && std::fs::symlink_metadata(fs.fw_root.join("brcm/BCM4345C0.raspberrypi,5-model-b.hcd")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_download_may_only_come_from_the_two_pinned_vendor_repositories() {
    let t = iyakki_shared::fwrpi5::table();
    for e in t.pack("rpi5").unwrap().files.iter() {
        assert!(host_ok(&t.url(&e.path)), "{}", e.path);
    }
    assert!(host_ok("https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git/plain/LICENSE.qcom?id=1a935bfb330d4a46786eaa903580db9e757b84fa"));
    assert!(!host_ok("https://raw.githubusercontent.com/someone/else/5d2295b633d94641253e16ba90fc847436fc9d4a/x"));
    assert!(!host_ok("http://raw.githubusercontent.com/RPi-Distro/firmware-nonfree/5d2295b633d94641253e16ba90fc847436fc9d4a/x"));
}

/// The pins in iyakki-shared (the Setup item) and the ones in iyakki-usb (`iyakki-usb rpi firmware fetch`) are two copies of one fact:
/// they must never drift apart (the base layer cannot name iyakki-usb, so this test is the tie).
#[test]
fn the_setup_item_pins_are_the_same_as_the_command_line_pins_of_iyakki_usb() {
    use iyakki_core_local::usb::rpifirmware as usb;
    let t = fwrpi5::table();
    let pf = t.pack("rpi5").unwrap();
    let mut seen = 0;
    let wifi = usb::find("rpi5-wifi").unwrap();
    let bt = usb::find("rpi5-bluetooth").unwrap();
    for (pack, doc_dest) in [(wifi, "LICENCE.cypress.wifi.copyright"), (bt, "LICENCE.cypress.bluetooth.copyright")] {
        let doc = pf.docs.iter().find(|e| e.path == doc_dest).expect(doc_dest);
        assert_eq!((doc.size, doc.sha256.as_str()), (pack.licence.size, pack.licence.sha256), "{}", pack.id);
        assert_eq!(t.url(doc_dest), format!("{}{}", pack.base_url, pack.licence.url_path), "{}", pack.id);
        for f in pack.files {
            let e = pf.files.iter().find(|e| e.path == f.dest).unwrap_or_else(|| panic!("{} is not pinned for the Setup item", f.dest));
            assert_eq!((e.size, e.sha256.as_str()), (f.size, f.sha256), "{}", f.dest);
            assert_eq!(t.url(f.dest), format!("{}{}", pack.base_url, f.url_path), "{}", f.dest);
            seen += 1;
        }
    }
    assert_eq!(seen, pf.files.len(), "no file pinned on one side only");
    // the log rules of both copies agree on the lines of a real board
    let wifi_log = "brcmfmac mmc1:0001:1: Direct firmware load for brcm/brcmfmac43455-sdio.raspberrypi,5-model-b.bin failed with error -2\n";
    let bt_log = "Bluetooth: hci0: Opcode 0x1003 failed: -38\n";
    assert!(fwrpi5::log_wants_wifi(wifi_log) && usb::needs_wifi_pack(wifi_log, false) && !usb::needs_wifi_pack(wifi_log, true));
    assert!(fwrpi5::log_wants_bluetooth(bt_log) && usb::needs_bluetooth_pack(bt_log, false));
    assert!(!fwrpi5::log_wants_wifi(bt_log) && !fwrpi5::log_wants_bluetooth(wifi_log));
    assert_eq!(rpi().source, Source::Rpi5);
}

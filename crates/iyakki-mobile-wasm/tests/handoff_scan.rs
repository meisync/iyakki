//! The OpenVPN hand-off of the phone app (F-MOB-51): what must stay true of its Android files, checked as text (no phone, no emulator): the provider is
//! not exported, serves one folder read only to the one app that was given the grant, the manifest names only the two OpenVPN packages to look at, the
//! shell hands over only those two and only a plain `.ovpn` name, and the file is removed at every start and when the profile is removed.

fn read(p: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/mobile").join(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
}

#[test]
fn the_handoff_files_keep_the_provider_private_read_only_and_limited_to_the_two_openvpn_apps() {
    let manifest = read("android/AndroidManifest.xml");
    let provider = read("android/src/org/iyakki/mobile/ProfileProvider.java");
    let main = read("android/src/org/iyakki/mobile/MainActivity.java");
    let app = read("app/app.js");
    // the provider is declared, private, with a grant for one intent at a time, and its authority is the one the shell builds addresses with
    let decl = manifest.split("<provider").nth(1).and_then(|r| r.split("/>").next()).expect("a provider is declared");
    assert!(decl.contains("android:exported=\"false\"") && decl.contains("android:grantUriPermissions=\"true\""), "{decl}");
    assert!(decl.contains("android:authorities=\"org.iyakki.mobile.profiles\"") && provider.contains("AUTHORITY = \"org.iyakki.mobile.profiles\""));
    // read only, plain names, one folder
    assert!(provider.contains("if (!\"r\".equals(mode))") && provider.contains("MODE_READ_ONLY"));
    for refused in ["insert", "delete", "update"] {
        assert!(provider.contains(&format!("public {} {refused}(", if refused == "insert" { "Uri" } else { "int" })) && provider.contains("UnsupportedOperationException(\"read only\")"), "{refused} is refused");
    }
    assert!(provider.contains("NAME = \"[a-z0-9][a-z0-9_-]{0,40}\\\\.ovpn\"") && provider.contains("getPathSegments().size() != 1"));
    // the manifest names exactly the two packages to look at, and the shell's list is the same two
    let queries = manifest.split("<queries>").nth(1).and_then(|r| r.split("</queries>").next()).expect("queries");
    let pkgs: Vec<&str> = queries.split("android:name=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
    assert_eq!(pkgs, ["net.openvpn.openvpn", "de.blinkt.openvpn"]);
    assert!(main.contains("OPENVPN_APPS = {\"net.openvpn.openvpn\", \"de.blinkt.openvpn\"}"));
    // the hand-over names one app, grants read for that one file, never writes, and never starts a tunnel
    assert!(main.contains("view.setPackage(pkg)") && main.contains("FLAG_GRANT_READ_URI_PERMISSION") && !main.contains("FLAG_GRANT_WRITE_URI_PERMISSION"));
    assert!(main.contains("Arrays.asList(OPENVPN_APPS).contains(pkg)") && main.contains("name.matches(ProfileProvider.NAME)"), "only the two apps and a plain name");
    // The app has its own WireGuard tunnel since F-MOB-19 (owner 2026-12-07), so "no VpnService anywhere" no longer holds. What stays true: the
    // OpenVPN hand-over (the two functions below) never starts or prepares any tunnel, and the app's own tunnel goes only through Android's
    // one-time VPN dialog (VpnService.prepare) and its own service, never through another app's.
    for (name, from, to) in [("handToOpenvpn", "public void handToOpenvpn(", "public void exportFile("), ("handOver", "private String handOver(", "private String reasonFor(")] {
        let body = main.split(from).nth(1).and_then(|r| r.split(to).next()).unwrap_or_else(|| panic!("{name} is in MainActivity"));
        assert!(!body.contains("VpnService") && !body.contains("prepare(") && !body.contains("WgVpnService"), "the OpenVPN hand-over ({name}) never starts a tunnel");
    }
    assert!(main.contains("android.net.VpnService.prepare(MainActivity.this)"), "the system's own VPN question is asked before the app's tunnel starts");
    assert!(!main.contains("net.openvpn.openvpn.") && !main.contains("de.blinkt.openvpn.api"), "no call into the other apps' tunnel control");
    // the file is in the private cache and goes at every start and when the profile is removed
    assert!(main.contains("new java.io.File(getCacheDir(), ProfileProvider.FOLDER)"));
    assert!(main.contains("ProfileProvider.clear(getCacheDir());\n        root = new FrameLayout(this);"), "removed at every start");
    assert!(main.contains("public void clearHandoff()") && app.contains("shell.clearHandoff()"), "removed with the profile");
    // the page offers it only for an OpenVPN profile and only when an OpenVPN app is installed
    // (the VPN screen was reworked into profile rows: the buttons exist only for an `openvpn` profile, one per installed OpenVPN app, and the
    // profile text goes to the shell only after a check that the profile is an `openvpn` one)
    assert!(app.contains("if (r.type === 'openvpn') {") && app.contains("shell.openvpnApps().split('\\n')") && app.contains("handToOpenvpn(r.id, pkg)"));
    assert!(app.contains("p.type !== 'openvpn'") && app.contains("shell.handToOpenvpn(pkg, 'iyakki-home.ovpn', p.text)"));
}

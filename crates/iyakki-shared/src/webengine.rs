//! Types moved out of `iyakki_agent::webengine` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



pub const NOT_INSTALLED: &str = "The full web engine is not installed in this image (see docs/FULL-BROWSER.md)";

/// The help the banner's button opens: an HTML page (kept short; the long version is docs/FULL-BROWSER.md).
pub const FULL_ENGINE_HELP_HTML: &str = "<html><head><title>The full web engine</title></head><body>\
<h1>The full web engine</h1>\
<p>The built-in reader shows documents and runs small scripts. YouTube, Gmail, Google Docs, Netflix, Slack, Notion, X, Facebook, Instagram and Maps need a full web engine (fast JavaScript, video, WebGL). This image does not have one.</p>\
<h2>Ways to get it</h2>\
<ul>\
<li>Boot the <b>web</b> image (any PC) or the <b>macweb</b> image (Intel Macs such as the Mac mini 2014): the engine is WPE WebKit in a helper program, and the BROWSER tile uses it by itself or when you press F.</li>\
<li>On a Raspberry Pi 5 (and any image without the engine) take the whole engine as one component from a store you pinned: Store, Setup, Full web engine, or ask the assistant to install the browser package. It is checked on this computer, kept on the data volume and can be removed again. Software rendering for now.</li>\
<li>Or build the <b>rpi5web</b> image variant for the Raspberry Pi 5 (ARCH=aarch64 dist/buildroot/build.sh rpi5web).</li>\
<li>Use <b>window mode</b> on a Linux desktop (./run.sh window): the host's WebKitGTK is the engine. On a Mac the window uses the built-in reader only.</li>\
</ul>\
<h2>Good to know</h2>\
<ul>\
<li>YouTube plays VP9 and Opus on the web images without H.264. For H.264 and AAC (TikTok and similar) the BROWSER offers the optional audio and video add-on, downloaded on your click.</li>\
<li>Sign-in and video need the clock to be right: a wrong date breaks HTTPS.</li>\
<li>Details: docs/FULL-BROWSER.md and docs/YOUTUBE-ON-IYAKKI.md in the source tree.</li>\
</ul></body></html>";

/// A folder name made only of letters, digits, `-`, `_` and `.` (never `.` alone or `..`), so a user name
/// cannot reach outside the profile directory.
pub fn safe_name(user: &str) -> String {
    let s: String = user.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(64).collect();
    if s.is_empty() { "_".into() } else { s }
}

/// The cage compositor and the cog browser of the `web` image.
pub const CAGE: &str = "/usr/bin/cage";
pub const COG: &str = "/usr/bin/cog";

/// Is the web engine of the `web` image in this image?
pub fn available() -> bool {
    std::path::Path::new(CAGE).is_file() && std::path::Path::new(COG).is_file()
}

/// Set by the desktop window: it runs on a development machine's desktop.
pub static HOST_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The desktop window (`iyakki-desktop`) says it runs on a development machine's desktop, so the helper may be the
/// WebKitGTK one of this repository and runs with the desktop's own environment.
pub fn set_host_mode(on: bool) {
    HOST_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A desktop session (window mode on a development machine, not the `web` image).
pub fn host_session() -> bool {
    HOST_MODE.load(std::sync::atomic::Ordering::Relaxed) && !available()
}

/// Which image variant gives a machine the full web engine (F-SDK-5801, F-SDK-2463): the machine's product name as the firmware reports it
/// (DMI `product_name` on a PC or Mac, the device-tree model on a Raspberry Pi). The code part of "ship the engine to the machines the owner
/// tests with": the build steps are `dist/buildroot/build.sh web|macweb|rpi5web`, the click-to-install component is the store package
/// `browser-package` (iyakki-agent `browserpkg`); this says which of them fits, so the banner and the chat tool can name the right one.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum EngineAdvice {
    /// The helper is already there: nothing to do.
    Installed,
    /// Apple Intel hardware: the `macweb` variant (Mac drivers plus the engine).
    MacWeb,
    /// Any other x86_64 PC (Lenovo, HP, a VM): the `web` variant.
    Web,
    /// A Raspberry Pi 5: the `rpi5web` variant (aarch64, software rendering for now).
    Rpi5Web,
    /// No image variant has the engine for this machine (an older Pi, an unknown board): use the reader or window mode.
    None,
}

impl EngineAdvice {
    /// The `build.sh` variant name, if there is one.
    pub fn variant(self) -> Option<&'static str> {
        match self {
            EngineAdvice::MacWeb => Some("macweb"),
            EngineAdvice::Web => Some("web"),
            EngineAdvice::Rpi5Web => Some("rpi5web"),
            EngineAdvice::Installed | EngineAdvice::None => None,
        }
    }
}

/// `product`: the machine's name; `aarch64`: the program is an aarch64 build; `helper_present`: the web helper program exists.
pub fn engine_advice(product: &str, aarch64: bool, helper_present: bool) -> EngineAdvice {
    if helper_present {
        return EngineAdvice::Installed;
    }
    let p = product.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    if aarch64 {
        // only the Pi 5 has a recipe (the board table of iyakki-stage1 says the same: Module 5, 500 and CM5 are one board)
        let rest = p.strip_prefix("Raspberry Pi").map(str::trim_start);
        return match rest {
            Some(r) if r.starts_with("5 ") || r.starts_with("500") || r.starts_with("Compute Module 5") => EngineAdvice::Rpi5Web,
            _ => EngineAdvice::None,
        };
    }
    // Apple's product names are model identifiers: a family name, a number, a comma and a number (`Macmini8,1`, `MacBookPro14,1`, `iMac18,2`)
    let apple_family = ["MacBookPro", "MacBookAir", "MacBook", "Macmini", "MacPro", "iMacPro", "iMac"].iter().find(|f| p.starts_with(**f));
    let is_apple = apple_family.is_some_and(|f| {
        let rest = &p[f.len()..];
        rest.split_once(',').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit()))
    });
    if is_apple {
        EngineAdvice::MacWeb
    } else {
        EngineAdvice::Web
    }
}

/// F-SDK-9973: the sentence the banner and the chat tool say for an advice: which image variant fits, or what to use instead. Words only; it never
/// installs anything (the install stays with the store package and its approval card).
pub fn advice_sentence(a: EngineAdvice) -> String {
    match a {
        EngineAdvice::Installed => "The web engine's helper is already in this image.".into(),
        EngineAdvice::MacWeb => "For this Mac the image variant that carries the full web engine is `macweb`; you can also take the browser package from your store.".into(),
        EngineAdvice::Web => "For this PC the image variant that carries the full web engine is `web` (the web image); you can also take the browser package from your store.".into(),
        EngineAdvice::Rpi5Web => "For this Raspberry Pi 5 take the full web engine from the Store (Setup, Full web engine): it comes from the store you pinned, at your click, and needs no new image. The image variant that carries it is `rpi5web`. Software rendering for now.".into(),
        EngineAdvice::None => "No image variant has the full web engine for this machine yet: use the built-in reader, or window mode on a Linux desktop.".into(),
    }
}

/// F-SDK-9973: [`engine_advice`] for this machine's product name, reading whether the helper program exists at `helper`.
pub fn machine_advice_for(product: &str, aarch64: bool, helper: &std::path::Path) -> EngineAdvice {
    engine_advice(product, aarch64, helper.is_file())
}

#[cfg(test)]
mod advice_tests {
    use super::*;

    #[test]
    fn each_machine_the_owner_tests_with_gets_the_variant_that_has_the_engine() {
        // identifiers as the firmware reports them
        assert_eq!(engine_advice("Macmini8,1", false, false), EngineAdvice::MacWeb, "Mac mini 2018");
        assert_eq!(engine_advice("MacBookPro14,1", false, false), EngineAdvice::MacWeb);
        assert_eq!(engine_advice("Macmini6,2", false, false), EngineAdvice::MacWeb, "Mac mini 2014 era");
        assert_eq!(engine_advice("iMac18,2", false, false), EngineAdvice::MacWeb);
        assert_eq!(engine_advice("81X1", false, false), EngineAdvice::Web, "a Lenovo model code");
        assert_eq!(engine_advice("HP Pavilion Laptop 16-af0xxx", false, false), EngineAdvice::Web);
        assert_eq!(engine_advice("MacBook Pro Clone", false, false), EngineAdvice::Web, "a name that only looks like Apple's is a PC");
        assert_eq!(engine_advice("", false, false), EngineAdvice::Web, "an unknown PC is a PC");
        assert_eq!(engine_advice("Raspberry Pi 5 Model B Rev 1.0\0", true, false), EngineAdvice::Rpi5Web);
        assert_eq!(engine_advice("Raspberry Pi 500 Rev 1.0", true, false), EngineAdvice::Rpi5Web);
        assert_eq!(engine_advice("Raspberry Pi 4 Model B Rev 1.5", true, false), EngineAdvice::None, "no recipe for a Pi 4");
        assert_eq!(engine_advice("linux,dummy-virt", true, false), EngineAdvice::None, "an aarch64 VM has no recipe yet");
    }

    #[test]
    fn a_machine_that_already_has_the_helper_is_left_alone_and_the_variant_names_are_build_names() {
        assert_eq!(engine_advice("Macmini8,1", false, true), EngineAdvice::Installed);
        assert_eq!(engine_advice("Raspberry Pi 5 Model B", true, true), EngineAdvice::Installed);
        assert_eq!(EngineAdvice::MacWeb.variant(), Some("macweb"));
        assert_eq!(EngineAdvice::Web.variant(), Some("web"));
        assert_eq!(EngineAdvice::Rpi5Web.variant(), Some("rpi5web"));
        assert_eq!(EngineAdvice::Installed.variant(), None);
        assert_eq!(EngineAdvice::None.variant(), None);
    }

    #[test]
    fn the_help_page_names_the_pi_5_variant() {
        assert!(FULL_ENGINE_HELP_HTML.contains("rpi5web"), "the banner's help page must say how a Raspberry Pi 5 gets the engine");
    }

    /// F-BROW-106: a Raspberry Pi 5 is told the way that needs no new image first: the engine from the Store, at a click.
    #[test]
    fn a_raspberry_pi_5_is_told_about_the_engine_from_the_store_before_the_image_variant() {
        let s = advice_sentence(EngineAdvice::Rpi5Web);
        let (store, variant) = (s.find("Store").expect("names the Store"), s.find("rpi5web").expect("still names the variant"));
        assert!(store < variant && s.contains("Full web engine") && s.contains("store you pinned"), "{s}");
        assert!(FULL_ENGINE_HELP_HTML.contains("Store, Setup"), "the help page says where the click is");
    }

    /// F-SDK-9973: the sentence the banner and the chat tool say for each advice; it names the variant and never promises what has no recipe.
    #[test]
    fn each_advice_has_a_sentence_that_names_the_variant_or_the_fallback() {
        assert!(advice_sentence(EngineAdvice::MacWeb).contains("macweb"));
        assert!(advice_sentence(EngineAdvice::Web).contains("web image") && advice_sentence(EngineAdvice::Web).contains("`web`"));
        assert!(advice_sentence(EngineAdvice::Rpi5Web).contains("rpi5web"));
        assert!(advice_sentence(EngineAdvice::Installed).contains("already"));
        let none = advice_sentence(EngineAdvice::None);
        assert!(none.contains("reader") && !none.contains("macweb"), "{none}");
        assert!(machine_advice_for("Macmini8,1", false, &std::path::Path::new("/nonexistent/helper")).variant() == Some("macweb"));
    }

    /// test-e 2026-12-10 (F-SDK-5801): the helper is looked for on the real disk: a real file there means installed, a missing one or a folder of that name does not.
    #[test]
    fn a_real_helper_file_means_installed_and_a_folder_of_that_name_or_a_missing_file_does_not() {
        let d = std::env::temp_dir().join(format!("iyakki-webengine-advice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a-folder-named-like-the-helper")).unwrap();
        let file = d.join("iyakki-webview-helper");
        std::fs::write(&file, b"#!/bin/sh\n").unwrap();
        assert_eq!(machine_advice_for("Macmini8,1", false, &file), EngineAdvice::Installed);
        assert_eq!(machine_advice_for("Raspberry Pi 5 Model B", true, &file), EngineAdvice::Installed);
        assert_eq!(machine_advice_for("81X1", false, &d.join("a-folder-named-like-the-helper")), EngineAdvice::Web, "a folder is not the helper program");
        assert_eq!(machine_advice_for("81X1", false, &d.join("missing")), EngineAdvice::Web);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(machine_advice_for("Macmini8,1", false, &file), EngineAdvice::MacWeb, "the helper was taken away: advice again");
        let _ = std::fs::remove_dir_all(&d);
    }
}

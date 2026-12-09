//! Named inks of the older pixel toolkit's screens (F-SDK-810, slice 2026-12-02).
//!
//! 2026-12-02 (F-SDK-8201, lane M1): the grounds, frames, mutes and accents below that were navy are now the PALETTE TOKENS of the Dark theme
//! (`ui::CARD`, `ui::BORDER`, `ui::ACCENT_MAIN`, `fx::CYAN` ...), which `Gfx` maps to the theme in force when it draws, so these tiles follow the
//! flavour and the light theme like every other screen. The Dark pictures change slightly (navy becomes the theme's grey-blue). Kept as they were
//! (no token says the same thing): the dark inks on a chip or a fill, the alert, warning and note plates, the share accents and the veil. To undo a
//! role: put its `rgb(..)` value back (the git history names each).
//! WHAT: the navy grounds, tints and accents that the legacy tiles of `iyakki-apps` wrote as `rgb(..)` literals, given a name by role.
//! Every value was the SAME bytes the screen drew with before (the roles named above moved onto tokens on 2026-12-02, the others are unchanged).
//! WHY: the colour ratchet (`iyakki-core/tests/hardcoded_colours.rs`) counts literals in the app code; a colour defined here, in the
//! module that defines colours, is one place to map onto the theme (F-SDK-8200) instead of many scattered numbers.
//! HOW TO REMOVE: when a role has a theme token, replace the use of the constant by the token and delete the constant here.
use crate::gfx::rgb;

/// A list row or a field plate at rest on the navy ground.
pub const PLATE: [u8; 4] = crate::ui::CARD;
/// The same plate under the pointer.
pub const PLATE_HOT: [u8; 4] = crate::ui::CARD_HOVER;
/// The empty part of a meter or a bar and a quiet row.
pub const TRACK: [u8; 4] = crate::ui::CARD_SEL;
/// A meter track that is a little darker (battery).
pub const TRACK_DEEP: [u8; 4] = crate::ui::CARD_HOVER;
/// The empty track of a service bar.
pub const TRACK_SERVICE: [u8; 4] = crate::ui::CARD;
/// A frame or an unchosen tab on the navy ground.
pub const FRAME_BLUE: [u8; 4] = crate::ui::BORDER;
/// A soft grey-blue for quiet text and buttons in the IDE panes.
pub const MUTE_BLUE: [u8; 4] = crate::ui::MUTED;
/// The same family, a little less blue (browser buttons).
pub const MUTE_GREY: [u8; 4] = crate::ui::DIM;
/// The IDE's cyan accent.
pub const CYAN: [u8; 4] = crate::fx::CYAN;
/// A key name in the git view.
pub const KEY_BLUE: [u8; 4] = crate::ui::ACCENT_MAIN;
/// A bad or removed mark (a soft red).
pub const BAD_SOFT: [u8; 4] = crate::ui::ERR;
/// The amber of the service pages.
pub const AMBER_SERVICE: [u8; 4] = crate::fx::AMBER;
/// Dark ink written on a light chip.
pub const INK_ON_CHIP: [u8; 4] = rgb(10, 12, 20);
/// Dark ink written on a light meter fill.
pub const INK_ON_FILL: [u8; 4] = rgb(10, 14, 28);
/// A strip that warns (a dark red).
pub const ALERT_STRIP: [u8; 4] = rgb(60, 30, 30);
/// A warning plate in the displays page (dark amber).
pub const WARN_PLATE: [u8; 4] = rgb(70, 52, 14);
/// A row of the displays page.
pub const ROW_NAVY: [u8; 4] = crate::ui::CARD_SEL;
/// A chosen-row base of the displays page.
pub const ROW_NAVY_LIGHT: [u8; 4] = crate::ui::CARD_SEL;
/// The browser's sheet for the camera and microphone question: ground and accent.
pub const ASK_GROUND: [u8; 4] = crate::ui::CARD;
pub const ASK_ACCENT: [u8; 4] = crate::ui::ACCENT_MAIN;
/// The browser's sheet for the warning (amber on brown): ground and accent.
pub const NOTE_GROUND: [u8; 4] = rgb(40, 30, 18);
pub const NOTE_ACCENT: [u8; 4] = rgb(230, 170, 90);
/// The accents of a screen-share and of a camera question.
pub const SHARE_RED: [u8; 4] = rgb(255, 110, 90);
pub const SHARE_ORANGE: [u8; 4] = rgb(255, 170, 70);
/// The link card of the chat: ground, frame and text.
pub const LINK_GROUND: [u8; 4] = crate::ui::CARD;
pub const LINK_FRAME: [u8; 4] = crate::ui::BORDER;
pub const LINK_TEXT: [u8; 4] = crate::ui::TEXT;
/// The assistant sheet of the browser: accent and ground.
pub const ASSIST_ACCENT: [u8; 4] = crate::ui::ACCENT_MAIN;
pub const ASSIST_GROUND: [u8; 4] = crate::fx::WELL;
/// The dim veil over the page behind the browser's assistant sheet (alpha 150).
pub const ASSIST_VEIL: [u8; 4] = [6, 8, 18, 150];

// ---- palette entries of the legacy tiles, named by value (lane M1 2026-12-02, generated) ----
// Every colour a legacy tile of `iyakki-apps` still wrote as a literal after the navy grounds went onto the Dark palette tokens: data colours (file
// types, genres), accents of a tile and the see-through shades over pictures. Same bytes as before, no picture changed; a name here is one place
// to map a role onto a Theme, Skin or Look token (F-SDK-8201) instead of a number in the drawing code.
pub const INK_000000_A120: [u8; 4] = [0, 0, 0, 120];
pub const INK_000000_A150: [u8; 4] = [0, 0, 0, 150];
pub const INK_000000_A170: [u8; 4] = [0, 0, 0, 170];
pub const INK_004CBE: [u8; 4] = rgb(0, 76, 190);
pub const INK_0A0D1A_A255: [u8; 4] = [10, 13, 26, 255];
pub const INK_0E101E_A255: [u8; 4] = [14, 16, 30, 255];
pub const INK_12141A_A255: [u8; 4] = [18, 20, 26, 255];
pub const INK_181624_A255: [u8; 4] = [24, 22, 36, 255];
pub const INK_18181C: [u8; 4] = rgb(24, 24, 28);
pub const INK_1E8C5A_A255: [u8; 4] = [30, 140, 90, 255];
pub const INK_202124: [u8; 4] = rgb(32, 33, 36);
pub const INK_22121C: [u8; 4] = rgb(34, 18, 28);
pub const INK_280006_A200: [u8; 4] = [40, 0, 6, 200];
pub const INK_281E0A: [u8; 4] = rgb(40, 30, 10);
pub const INK_465A8C: [u8; 4] = rgb(70, 90, 140);
pub const INK_466ED2_A190: [u8; 4] = [70, 110, 210, 190];
pub const INK_4F8CFF: [u8; 4] = rgb(79, 140, 255);
pub const INK_58BEEB: [u8; 4] = rgb(88, 190, 235);
pub const INK_5AA0FF: [u8; 4] = rgb(90, 160, 255);
pub const INK_5ADCE6: [u8; 4] = rgb(90, 220, 230);
pub const INK_64E6FF: [u8; 4] = rgb(100, 230, 255);
pub const INK_6E7896: [u8; 4] = rgb(110, 120, 150);
pub const INK_6EBEFF: [u8; 4] = rgb(110, 190, 255);
pub const INK_6EE196: [u8; 4] = rgb(110, 225, 150);
pub const INK_6EFF96: [u8; 4] = rgb(110, 255, 150);
pub const INK_767676: [u8; 4] = rgb(118, 118, 118);
pub const INK_7882BE: [u8; 4] = rgb(120, 130, 190);
pub const INK_78AFFF: [u8; 4] = rgb(120, 175, 255);
pub const INK_78BEFF: [u8; 4] = rgb(120, 190, 255);
pub const INK_78C8C8: [u8; 4] = rgb(120, 200, 200);
pub const INK_78C8FF: [u8; 4] = rgb(120, 200, 255);
pub const INK_78C8FF_A255: [u8; 4] = [120, 200, 255, 255];
pub const INK_78E6FF_A230: [u8; 4] = [120, 230, 255, 230];
pub const INK_828CAA: [u8; 4] = rgb(130, 140, 170);
pub const INK_82B4FF: [u8; 4] = rgb(130, 180, 255);
pub const INK_82E68C: [u8; 4] = rgb(130, 230, 140);
pub const INK_8C96B9: [u8; 4] = rgb(140, 150, 185);
pub const INK_8CBEE6: [u8; 4] = rgb(140, 190, 230);
pub const INK_963232: [u8; 4] = rgb(150, 50, 50);
pub const INK_965AD7: [u8; 4] = rgb(150, 90, 215);
pub const INK_9696FF: [u8; 4] = rgb(150, 150, 255);
pub const INK_96A0BE: [u8; 4] = rgb(150, 160, 190);
pub const INK_96AAFF: [u8; 4] = rgb(150, 170, 255);
pub const INK_96D28C: [u8; 4] = rgb(150, 210, 140);
pub const INK_96D7A0: [u8; 4] = rgb(150, 215, 160);
pub const INK_96DCFF: [u8; 4] = rgb(150, 220, 255);
pub const INK_A774FF: [u8; 4] = rgb(167, 116, 255);
pub const INK_AA8CFF: [u8; 4] = rgb(170, 140, 255);
pub const INK_AA96FF: [u8; 4] = rgb(170, 150, 255);
pub const INK_AAB4CD: [u8; 4] = rgb(170, 180, 205);
pub const INK_B0E25C: [u8; 4] = rgb(176, 226, 92);
pub const INK_BEAAFF_A255: [u8; 4] = [190, 170, 255, 255];
pub const INK_BEC6DE: [u8; 4] = rgb(190, 198, 222);
pub const INK_BEC8E1: [u8; 4] = rgb(190, 200, 225);
pub const INK_C4D0FF: [u8; 4] = rgb(196, 208, 255);
pub const INK_C88CFF: [u8; 4] = rgb(200, 140, 255);
pub const INK_C8CCD6: [u8; 4] = rgb(200, 204, 214);
pub const INK_C8CFE4: [u8; 4] = rgb(200, 207, 228);
pub const INK_C8D0E6: [u8; 4] = rgb(200, 208, 230);
pub const INK_C8D278: [u8; 4] = rgb(200, 210, 120);
pub const INK_C8D7F0: [u8; 4] = rgb(200, 215, 240);
pub const INK_CDD4E8: [u8; 4] = rgb(205, 212, 232);
pub const INK_D6DAE4: [u8; 4] = rgb(214, 218, 228);
pub const INK_DEE2F0: [u8; 4] = rgb(222, 226, 240);
pub const INK_E6C896: [u8; 4] = rgb(230, 200, 150);
pub const INK_E8EAED: [u8; 4] = rgb(232, 234, 237);
pub const INK_ECEEF5: [u8; 4] = rgb(236, 238, 245);
pub const INK_EEE270: [u8; 4] = rgb(238, 226, 112);
pub const INK_F078DC: [u8; 4] = rgb(240, 120, 220);
pub const INK_F0D25A: [u8; 4] = rgb(240, 210, 90);
pub const INK_F0F1F5: [u8; 4] = rgb(240, 241, 245);
pub const INK_F1F3F4: [u8; 4] = rgb(241, 243, 244);
pub const INK_F7F8FB: [u8; 4] = rgb(247, 248, 251);
pub const INK_FF3C46: [u8; 4] = rgb(255, 60, 70);
pub const INK_FF3CAA: [u8; 4] = rgb(255, 60, 170);
pub const INK_FF4650: [u8; 4] = rgb(255, 70, 80);
pub const INK_FF5A5A: [u8; 4] = rgb(255, 90, 90);
pub const INK_FF6348: [u8; 4] = rgb(255, 99, 72);
pub const INK_FF6464: [u8; 4] = rgb(255, 100, 100);
pub const INK_FF6B9A: [u8; 4] = rgb(255, 107, 154);
pub const INK_FF7878: [u8; 4] = rgb(255, 120, 120);
pub const INK_FF7882: [u8; 4] = rgb(255, 120, 130);
pub const INK_FF78BE: [u8; 4] = rgb(255, 120, 190);
pub const INK_FF82AA: [u8; 4] = rgb(255, 130, 170);
pub const INK_FF8CBE: [u8; 4] = rgb(255, 140, 190);
pub const INK_FF9628_A230: [u8; 4] = [255, 150, 40, 230];
pub const INK_FF963C: [u8; 4] = rgb(255, 150, 60);
pub const INK_FF963C_A255: [u8; 4] = [255, 150, 60, 255];
pub const INK_FF965A: [u8; 4] = rgb(255, 150, 90);
pub const INK_FFA028: [u8; 4] = rgb(255, 160, 40);
pub const INK_FFAA5A: [u8; 4] = rgb(255, 170, 90);
pub const INK_FFAA78: [u8; 4] = rgb(255, 170, 120);
pub const INK_FFB840: [u8; 4] = rgb(255, 184, 64);
pub const INK_FFB84D: [u8; 4] = rgb(255, 184, 77);
pub const INK_FFBE5A: [u8; 4] = rgb(255, 190, 90);
pub const INK_FFC85A: [u8; 4] = rgb(255, 200, 90);
pub const INK_FFCD5A: [u8; 4] = rgb(255, 205, 90);
pub const INK_FFD778: [u8; 4] = rgb(255, 215, 120);
pub const INK_FFDC46_A150: [u8; 4] = [255, 220, 70, 150];
pub const INK_FFDC5A: [u8; 4] = rgb(255, 220, 90);
pub const INK_FFE678: [u8; 4] = rgb(255, 230, 120);
pub const INK_FFE678_A230: [u8; 4] = [255, 230, 120, 230];
pub const INK_FFFFFF_A200: [u8; 4] = [255, 255, 255, 200];

#[cfg(test)]
mod tests {
    /// Every `INK_RRGGBB` (or `INK_RRGGBB_Annn`) constant says in its name the bytes it holds ("the SAME bytes the screen drew with before"): the
    /// name, read back from the source, must match the value the compiler built, and no name may stand for two values.
    #[test]
    fn every_named_ink_holds_the_bytes_its_name_says() {
        let src = include_str!("legacy_ink.rs");
        let mut seen = std::collections::BTreeSet::new();
        let mut count = 0;
        for line in src.lines().filter(|l| l.starts_with("pub const INK_")) {
            let first = line["pub const INK_".len()..].chars().next().unwrap_or(' ');
            // INK_ON_CHIP and the like are named by role; only the `INK_RRGGBB` ones carry their bytes in the name
            if !first.is_ascii_hexdigit() || !line["pub const INK_".len()..].split(':').next().unwrap().chars().take(6).all(|c| c.is_ascii_hexdigit()) {
                continue;
            }
            let name = line["pub const ".len()..].split(':').next().unwrap();
            let hex = &name["INK_".len()..];
            let (rgb_hex, alpha) = match hex.split_once("_A") {
                Some((c, a)) => (c, a.parse::<u8>().unwrap_or_else(|_| panic!("{name}: the alpha is a decimal"))),
                None => (hex, 255),
            };
            assert_eq!(rgb_hex.len(), 6, "{name}");
            let byte = |i: usize| u8::from_str_radix(&rgb_hex[i..i + 2], 16).unwrap_or_else(|_| panic!("{name}: not hex"));
            let want = [byte(0), byte(2), byte(4), alpha];
            let rhs = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
            let got: [u8; 4] = if let Some(args) = rhs.strip_prefix("rgb(") {
                let v: Vec<u8> = args.trim_end_matches(')').split(',').map(|x| x.trim().parse().unwrap()).collect();
                crate::gfx::rgb(v[0], v[1], v[2])
            } else {
                let v: Vec<u8> = rhs.trim_matches(|c| c == '[' || c == ']').split(',').map(|x| x.trim().parse().unwrap()).collect();
                [v[0], v[1], v[2], v[3]]
            };
            assert_eq!(got, want, "{name} does not hold the bytes it is named for");
            assert!(seen.insert(name.to_string()), "{name} is defined twice");
            count += 1;
        }
        assert!(count >= 90, "the list was read ({count} inks)");
    }
}

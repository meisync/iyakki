//! The table of the Browser page's sections (the sixteen sub-pages of the old screen: Pages, Graphics, Devices, Search with Short words, the assistant in the
//! browser, Block, Speed, Developer tools, Protect, Cert, Bad sites, Proxy, Media, Choices, Sites, Add-on) and the custom headers button. They share one
//! structure, so one generic panel draws them: each section is a title, rows (a switch, a choice, an info line or a list of lines) and buttons (a plain action,
//! a question first, or a form). What a row holds now comes from the port's [`crate::ports::Snapshot`] by the row's key; a row whose key the snapshot does not
//! hold is not drawn. The words of a row's help may be replaced by the snapshot's `<key>.help` text, a button is shown only when its `show_if` text is not empty.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RK {
    Switch,
    Choice,
    /// A title and a help text: the snapshot's `<key>.title` and `<key>.help` replace the table's words when present.
    Info,
    /// Lines with an id each; with `act` set, each line has a button.
    Lines,
}

#[derive(Clone, Copy, Debug)]
pub struct RowDesc {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: RK,
    /// Only an administrator changes it (everybody sees it).
    pub admin: bool,
    /// Ask first: the question when it is switched on, and when it is switched off.
    pub ask: Option<(&'static str, &'static str)>,
    /// The key that does it from the keyboard (the old page's key), or `\0`.
    pub hot: char,
    /// For lines: the id of the button of one line (`<act>:<line id>`) and its label.
    pub act: &'static str,
    pub act_label: &'static str,
    /// For lines: what is said when there are none.
    pub empty: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldDesc {
    pub label: &'static str,
    pub hint: &'static str,
    /// A path (a file to choose; typed here).
    pub path: bool,
    /// The snapshot text the field starts with, or empty.
    pub init: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct FormDesc {
    pub title: &'static str,
    pub fields: &'static [FieldDesc],
}

#[derive(Clone, Copy, Debug)]
pub struct BtnDesc {
    pub id: &'static str,
    pub label: &'static str,
    pub primary: bool,
    pub admin: bool,
    /// Ask first (empty: do it).
    pub ask: &'static str,
    pub danger: bool,
    pub form: Option<FormDesc>,
    /// Shown only when the snapshot has this text and it is not empty (empty here: always shown).
    pub show_if: &'static str,
    pub hot: char,
}

#[derive(Clone, Copy, Debug)]
pub struct SectionDesc {
    pub id: &'static str,
    pub title: &'static str,
    pub rows: &'static [RowDesc],
    pub buttons: &'static [BtnDesc],
}

const ROW: RowDesc = RowDesc { key: "", label: "", help: "", kind: RK::Switch, admin: false, ask: None, hot: '\0', act: "", act_label: "", empty: "" };
const BTN: BtnDesc = BtnDesc { id: "", label: "", primary: false, admin: false, ask: "", danger: false, form: None, show_if: "", hot: '\0' };
const FIELD: FieldDesc = FieldDesc { label: "", hint: "", path: false, init: "" };

const WARN_ON: &str = "Protect your browser data? Cookies, sign-ins and site storage are encrypted with a key kept in your vault, which your login password opens, and are decrypted only in memory while you are signed in. Close the browser first. If you forget your password the protected data cannot be recovered: you can only reset it, and you will be signed out of every site. Files that were plain on the drive are overwritten with zeros and removed, which a flash drive may not honour.";
const WARN_OFF: &str = "Stop protecting your browser data? Cookies and sign-ins become plain files on the drive again, readable by anybody who can read the drive. Close the browser first.";
const WARN_CLEAR: &str = "Clear browsing data? This removes cookies and site data (you will be signed out of websites), the tabs the browser kept for reopening, and the history. Saved passwords, bookmarks and settings stay. This cannot be undone.";
const WARN_RESET: &str = "Delete all browser data (cookies, sign-ins, site storage)? You will be signed out of every site. This cannot be undone.";

/// The sections, in the order of the old page.
pub static SECTIONS: &[SectionDesc] = &[
    SectionDesc {
        id: "pages",
        title: "Pages",
        rows: &[
            RowDesc { key: "js_all", label: "Run scripts on every site", help: "Pages can change themselves, load more content and answer clicks. Scripts run in a sandbox with time and memory limits. When this is off, scripts run only on the sites you allow (allow it per site on the page).", hot: 'a', ..ROW },
            RowDesc { key: "images", label: "Show pictures", help: "PNG, JPEG and GIF pictures are fetched after the text.", hot: 'i', ..ROW },
            RowDesc { key: "styles", label: "Apply style sheets", help: "Colours, sizes and layout from the page's own style sheets.", hot: 's', ..ROW },
            RowDesc { key: "cookies", label: "Accept cookies", help: "Let sites remember you for this session (sign-ins, preferences). Off: none are sent or kept.", hot: 'c', ..ROW },
            RowDesc { key: "keep_signed_in", label: "Keep me signed in on websites", help: "Cookies and site data stay on this computer in your own private folder (inside your encrypted home when you have one), so you do not have to sign in to websites again after a restart or a sign-out. Off: every visit starts signed out.", hot: 'S', ..ROW },
            RowDesc { key: "reopen_session", label: "Reopen my browser where I left off", help: "At your next sign-in the browser opens the pages that were open and the tab you were on, and keeps you signed in on sites that end a sign-in when the browser closes. Only addresses and titles are kept, never page contents, forms or passwords; an address with a sign-in code in it is kept without it.", hot: 'R', ..ROW },
            RowDesc { key: "smooth", label: "Smooth pages (faster, softer)", help: "YouTube, Google and other big pages are drawn at half the width and height, a quarter of the pixels, so scrolling and video keep up on this computer. Text and pictures look softer. Off: sharp, but slower here.", hot: 'm', ..ROW },
        ],
        buttons: &[],
    },
    SectionDesc {
        id: "graphics",
        title: "Graphics",
        rows: &[
            RowDesc { key: "gfx", label: "Graphics", help: "", kind: RK::Info, ..ROW },
            RowDesc { key: "accel_me", label: "Graphics acceleration of the full browser, for you", help: "Compositing, drawing, video decoding and WebGL on the graphics card where the computer has a working one. It applies the next time the engine starts.", hot: 'G', ..ROW },
            RowDesc { key: "accel_all", label: "Graphics acceleration, for the whole computer", help: "An administrator's switch: off here turns it off for everybody.", admin: true, hot: 'C', ..ROW },
        ],
        buttons: &[BtnDesc { id: "gfx_change", label: "Change the graphics mode", admin: true, hot: 'g', ..BTN }, BtnDesc { id: "gfx_retry", label: "Try the card again", admin: true, show_if: "gfx.fallback", hot: 't', ..BTN }],
    },
    SectionDesc {
        id: "devices",
        title: "Cameras and microphones you marked \"don't use\"",
        rows: &[RowDesc { key: "dev.hidden", label: "Hidden devices", kind: RK::Lines, act: "dev_use", act_label: "Use again", ..ROW }],
        buttons: &[],
    },
    SectionDesc {
        id: "search",
        title: "Search",
        rows: &[RowDesc { key: "search", label: "Search engine", help: "Words typed in the address bar are searched here (Google, Bing and DuckDuckGo ask for checks this browser cannot pass).", kind: RK::Choice, hot: 'e', ..ROW }, RowDesc { key: "short", label: "Short words", help: "", kind: RK::Info, ..ROW }],
        buttons: &[
            BtnDesc {
                id: "short_add",
                label: "Add short word",
                form: Some(FormDesc { title: "Add a short word", fields: &[FieldDesc { label: "Word (1 to 12 lowercase letters or digits)", hint: "for example yt", ..FIELD }, FieldDesc { label: "Address with %s where the search words go", hint: "https://www.youtube.com/results?search_query=%s", ..FIELD }] }),
                hot: 'w',
                ..BTN
            },
            BtnDesc { id: "short_remove", label: "Remove short word", form: Some(FormDesc { title: "Remove a short word", fields: &[FieldDesc { label: "Word", hint: "one of your own words", ..FIELD }] }), hot: 'W', ..BTN },
        ],
    },
    SectionDesc { id: "agent", title: "The assistant in your browser", rows: &[RowDesc { key: "agent", label: "Assistant access to your browser", help: "", kind: RK::Info, ..ROW }], buttons: &[] },
    SectionDesc {
        id: "block",
        title: "Ads and trackers",
        rows: &[
            RowDesc { key: "block", label: "Block ads and trackers", help: "Requests your lists name are not sent, in the reader and in the full web engine.", hot: 'b', ..ROW },
            RowDesc { key: "block.lists", label: "Lists", kind: RK::Lines, empty: "None downloaded yet. Download fetches EasyList and EasyPrivacy from easylist.to; both are free, and nothing is shipped with the system.", ..ROW },
            RowDesc { key: "job", label: "Working", help: "", kind: RK::Info, ..ROW },
        ],
        buttons: &[
            BtnDesc { id: "block_dl", label: "Download lists", primary: true, hot: 'l', ..BTN },
            BtnDesc { id: "block_ub", label: "uBlock filters", hot: 'v', ..BTN },
            BtnDesc { id: "block_up", label: "Update", hot: 'n', ..BTN },
            BtnDesc { id: "block_url", label: "Add address", form: Some(FormDesc { title: "Add a filter list", fields: &[FieldDesc { label: "Address (https://...)", hint: "https://example.org/list.txt", ..FIELD }] }), hot: 'u', ..BTN },
            BtnDesc { id: "block_file", label: "Add file", form: Some(FormDesc { title: "Add a filter list file", fields: &[FieldDesc { label: "File path", hint: "/path/to/list.txt", path: true, ..FIELD }] }), hot: 'o', ..BTN },
            BtnDesc { id: "block_rm", label: "Remove lists", ask: "Remove every downloaded filter list? Blocking stops until you download one again.", danger: true, hot: 'r', ..BTN },
        ],
    },
    SectionDesc {
        id: "speed",
        title: "Speed and memory",
        rows: &[RowDesc { key: "cache", label: "Cache size", help: "The browser keeps pages, pictures, styles and scripts so the next visit is faster. It shrinks by itself when the computer is short of memory.", kind: RK::Choice, hot: 'k', ..ROW }, RowDesc { key: "speed.numbers", label: "What it holds", kind: RK::Lines, ..ROW }],
        buttons: &[BtnDesc { id: "cache_clear", label: "Clear cache", hot: 'x', ..BTN }],
    },
    SectionDesc { id: "devtools", title: "Developer tools", rows: &[RowDesc { key: "devtools", label: "Developer tools for the chat agent", help: "Lets the chat assistant list failed requests, how long the page took to load and the console errors of the pages you have open here, so it can tell you why a page is broken or slow. Addresses are kept without query strings or tokens; turning this off forgets what was collected.", hot: 'd', ..ROW }], buttons: &[] },
    SectionDesc { id: "clear", title: "Browsing data", rows: &[], buttons: &[BtnDesc { id: "clear_data", label: "Clear browsing data", ask: WARN_CLEAR, danger: true, hot: 'U', ..BTN }] },
    SectionDesc {
        id: "protect",
        title: "Protect browser data",
        rows: &[RowDesc { key: "protect", label: "Protect browser data", help: "Encrypts cookies and site data with a key in your vault, opened by your login password; open only while you are signed in. Forgotten password: the data cannot be recovered, only reset.", ask: Some((WARN_ON, WARN_OFF)), hot: 'P', ..ROW }],
        buttons: &[BtnDesc { id: "reset_data", label: "Reset browser data", ask: WARN_RESET, danger: true, hot: 'X', ..BTN }],
    },
    SectionDesc {
        id: "cert",
        title: "Check a site's certificate",
        rows: &[RowDesc { key: "cert.result", label: "Certificate", kind: RK::Lines, ..ROW }],
        buttons: &[BtnDesc {
            id: "cert_check",
            label: "Check a site",
            primary: true,
            form: Some(FormDesc { title: "Certificate of a site", fields: &[FieldDesc { label: "Address", hint: "for example www.example.org or example.org:8443", ..FIELD }] }),
            hot: 'K',
            ..BTN
        }],
    },
    SectionDesc {
        id: "bad",
        title: "Known-bad sites",
        rows: &[RowDesc { key: "bad", label: "Known-bad sites", help: "Sites on this list are never opened (and every site under them); the page says why instead. Nothing is shipped: the list is yours.", hot: 'I', ..ROW }],
        buttons: &[
            BtnDesc { id: "bad_add", label: "Add a site", form: Some(FormDesc { title: "Never open a site", fields: &[FieldDesc { label: "Site", hint: "for example example.org: every site under it is covered too", ..FIELD }, FieldDesc { label: "Why (optional)", hint: "shown on the page that explains the refusal", ..FIELD }] }), hot: 'J', ..BTN },
            BtnDesc { id: "bad_remove", label: "Take a site off", form: Some(FormDesc { title: "Take a site off the list", fields: &[FieldDesc { label: "Site", hint: "as listed, or all to empty the list", ..FIELD }] }), hot: 'O', ..BTN },
        ],
    },
    SectionDesc {
        id: "proxy",
        title: "Browser proxy",
        rows: &[RowDesc { key: "proxy", label: "Browser proxy", help: "Pages go through this HTTP proxy (host:port): it sees which sites you visit, not what is in them. Applies the next time the browser starts.", kind: RK::Info, ..ROW }],
        buttons: &[BtnDesc { id: "proxy_set", label: "Change the proxy", form: Some(FormDesc { title: "Browser proxy", fields: &[FieldDesc { label: "Proxy", hint: "host:port, for example proxy.example:3128; empty turns it off", init: "proxy.value", ..FIELD }] }), hot: 'N', ..BTN }],
    },
    SectionDesc {
        id: "media",
        title: "Video and sound",
        rows: &[
            RowDesc { key: "video_cap", label: "Video quality", help: "The tallest video the web engine asks a page for. A lower number keeps a slow computer smooth; Automatic lets the page choose. Applies to the next page.", kind: RK::Choice, hot: 'q', ..ROW },
            RowDesc { key: "codecs", label: "Audio and video add-on decoders", help: "When the administrator installed the add-on, pages may use it for H.264 video and AAC sound. Off: pages that need it are told the engine cannot play them. Applies to the next page.", hot: 'y', ..ROW },
            RowDesc { key: "hwdecode", label: "Hardware video decoding", help: "Uses the graphics chip to decode video when it has a driver for it (VA-API); falls back to the processor by itself. A setting of this computer; an administrator changes it. Applies the next time the web engine starts.", admin: true, hot: 'z', ..ROW },
        ],
        buttons: &[],
    },
    SectionDesc {
        id: "choices",
        title: "What is kept of protected browser data",
        rows: &[
            RowDesc { key: "writeback", label: "Write back", help: "The open copy is sealed again at this interval, so a crash loses little. Acts once Protect browser data is on.", kind: RK::Choice, hot: 'Z', ..ROW },
            RowDesc { key: "lock_seal", label: "Seal when the screen locks", help: "The decrypted copy is removed from memory when you lock the screen and comes back when you unlock.", hot: 'L', ..ROW },
            RowDesc { key: "clear_cookies", label: "Leave cookies out at sign-out", help: "Cookies are not written into the sealed file when you sign out (the sites ask you to sign in again).", hot: 'Y', ..ROW },
            RowDesc { key: "choices.never", label: "Never keep the data of these sites", kind: RK::Info, ..ROW },
            RowDesc { key: "choices.clear", label: "Leave the data of these sites out at sign-out", kind: RK::Info, ..ROW },
        ],
        buttons: &[
            BtnDesc { id: "sites_never", label: "Edit never-kept sites", form: Some(FormDesc { title: "Sites never kept", fields: &[FieldDesc { label: "Sites", hint: "example.com, shop.example.org (empty: none)", init: "choices.never.value", ..FIELD }] }), hot: 'B', ..BTN },
            BtnDesc { id: "sites_clear", label: "Edit left-out sites", form: Some(FormDesc { title: "Sites left out at sign-out", fields: &[FieldDesc { label: "Sites", hint: "example.com, shop.example.org (empty: none)", init: "choices.clear.value", ..FIELD }] }), hot: 'D', ..BTN },
        ],
    },
    SectionDesc {
        id: "sites",
        title: "Sites",
        rows: &[
            RowDesc { key: "js.sites", label: "Sites allowed to run scripts", kind: RK::Lines, empty: "None yet. Press j on a page in the browser to allow one.", ..ROW },
            RowDesc { key: "media.sites", label: "Sites you allowed or blocked for camera, microphone and screen", kind: RK::Lines, ..ROW },
        ],
        buttons: &[
            BtnDesc { id: "js_forget", label: "Forget script sites", ask: "Forget the sites allowed to run scripts?", danger: true, hot: 'f', ..BTN },
            BtnDesc { id: "forget_site", label: "Forget a camera site", form: Some(FormDesc { title: "Forget a site", fields: &[FieldDesc { label: "Site (as listed)", hint: "for example meet.example.org", ..FIELD }] }), hot: 'F', ..BTN },
        ],
    },
    SectionDesc { id: "addon", title: "Audio and video add-on", rows: &[RowDesc { key: "addon", label: "Audio and video add-on", help: "", kind: RK::Info, ..ROW }], buttons: &[] },
    SectionDesc { id: "headers", title: "Custom headers", rows: &[], buttons: &[BtnDesc { id: "headers", label: "Custom headers", primary: false, hot: 'H', ..BTN }] },
];

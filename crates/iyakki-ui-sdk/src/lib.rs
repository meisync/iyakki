//! The IYAKKI UI SDK (docs/development/UI-SDK.md, design in UI-SDK-DESIGN.md).
//!
//! An app implements [`app::UiApp`]: `event` and `view`. `view` draws through [`canvas::Canvas`], which is either pixels
//! ([`raster::RasterCanvas`]) or a recorded [`list::DisplayList`] that a browser or client draws. Layout uses size classes
//! ([`size`]); colours come from the Look through [`cx::UiCx`]; the dock, wallpaper, screens and views are in [`desktop`]. The
//! [`host::Host`] drives an app the same way on every target.

#[cfg(feature = "uikit")]
pub mod app;
pub mod themecolours;
#[cfg(feature = "uikit")]
pub mod browser;
pub mod askquestion;
pub mod assistant;
pub mod declare;
/// The vault as a tree (entry names, folders, rows, suggestions): the plain model of `iyakki-vault-model`, the same code the real vault uses.
pub mod vaulttree {
    pub use iyakki_vault_model::*;
}
pub mod cameras;
pub mod bgport;
pub mod filewatch;
/// Work on a worker thread with a state the heartbeat polls, a progress row and Cancel (owner 2026-12-20). HOW to remove: delete `jobs.rs` and `jobs_tests.rs`.
pub mod jobs;
pub mod stereo;
/// F-IDE-162: the IDE workspaces that work in the background (list, pause, stop). HOW to remove: delete `workspaces.rs`.
pub mod workspaces;
#[cfg(feature = "uikit")]
pub mod camadmin;
#[cfg(feature = "uikit")]
pub mod cameraview;
#[cfg(feature = "uikit")]
pub mod stereocalib;
#[cfg(feature = "uikit")]
pub mod stereoview;
pub mod canvas;
pub mod features;
/// F-IDE-93: the AI IDE's Background line over the core's work ledger. HOW to remove: delete `work.rs`, `workview.rs`, `workview_tests.rs`.
pub mod work;
pub mod otherruns;
/// F-IDE-130..135: the AI IDE's agent inbox (filters, answering, the switcher). HOW to remove: delete `agentinbox.rs`, `agentinboxview.rs` and their tests.
pub mod agentinbox;
#[cfg(feature = "uikit")]
pub mod agentinboxview;
#[cfg(feature = "uikit")]
pub mod workview;
/// F-SDK-9995: the Work pane (items by state, the DAG, the cards that wait, cancel, pause, retry, plan accept) over `WorkPort`. HOW to remove: delete `workpane.rs` and `workpane_tests.rs` and the port calls marked F-SDK-9995 in `work.rs`.
#[cfg(feature = "uikit")]
pub mod workpane;
pub mod handsoff;
pub mod phone;
#[cfg(feature = "uikit")]
pub mod phoneview;
pub mod machines;
#[cfg(feature = "uikit")]
pub mod machinesview;
pub mod hostswitch;
#[cfg(feature = "uikit")]
pub mod handsoffview;
#[cfg(feature = "uikit")]
pub mod featuresview;
#[cfg(feature = "uikit")]
pub mod featuremapview;
pub mod files;
pub mod appdata;
pub mod filesdrives;
/// F-SDK-9900: the "This computer" place of a connected window and the port of the core's host door. HOW to remove: delete `hostdoor.rs`.
pub mod hostdoor;
pub mod filesscope;
pub mod places;
pub mod objectplace;
/// F-SDK-5900: a place behind a FilesPort (a server, a host folder, a mounted drive): read only, consent first. HOW to remove: delete `placeport.rs`,
/// `placeport_tests.rs` and these two lines.
pub mod placeport;
pub mod firewall;
pub mod hostfiles;
#[cfg(feature = "uikit")]
pub mod editorview;
pub mod terminal;
#[cfg(feature = "uikit")]
pub mod touchcheck;
pub mod zoom;
#[cfg(feature = "uikit")]
pub mod terminalview;
pub mod exitchord;
#[cfg(feature = "uikit")]
pub mod filesview;
#[cfg(feature = "uikit")]
pub mod askcard;
#[cfg(feature = "uikit")]
pub mod listview;
#[cfg(feature = "uikit")]
pub mod splitview;
#[cfg(feature = "uikit")]
pub mod scrollarea;
#[cfg(feature = "uikit")]
pub mod hitclip;
#[cfg(feature = "uikit")]
pub mod checkup;
#[cfg(feature = "uikit")]
pub mod lab;
#[cfg(feature = "uikit")]
pub mod learn;
pub mod setup;
pub mod store;
pub mod storex;
#[cfg(feature = "uikit")]
pub mod voice;
pub mod dictation;
#[cfg(feature = "uikit")]
pub mod dictate;
#[cfg(feature = "uikit")]
pub mod openaddress;
#[cfg(feature = "uikit")]
pub mod assist;
#[cfg(feature = "uikit")]
pub mod recorder;
#[cfg(feature = "uikit")]
pub mod mine;
#[cfg(feature = "uikit")]
pub mod tales;
pub mod talestools;
#[cfg(feature = "uikit")]
pub mod system;
#[cfg(feature = "uikit")]
pub mod manual;
#[cfg(feature = "uikit")]
pub mod mesh;
#[cfg(feature = "uikit")]
pub mod rag;
#[cfg(feature = "uikit")]
pub mod inbox;
pub mod git;
pub mod board;
pub mod boardplus;
#[cfg(feature = "uikit")]
pub mod diffview;
#[cfg(feature = "uikit")]
pub mod diffparts;
pub mod k8s;
pub mod dash;
#[cfg(feature = "uikit")]
pub mod chart;
pub mod scrollroute;
#[cfg(feature = "uikit")]
pub mod scrolltest;
#[cfg(feature = "uikit")]
pub mod walktest;
#[cfg(feature = "uikit")]
pub mod testkit;
#[cfg(feature = "uikit")]
pub mod testkit_device;
#[cfg(feature = "uikit")]
pub mod treeview;
#[cfg(feature = "uikit")]
pub mod audioview;
pub mod barcode;
#[cfg(feature = "uikit")]
pub mod barcodeview;
#[cfg(feature = "uikit")]
pub mod mediaview;
pub mod media;
#[cfg(feature = "uikit")]
pub mod chatmd;
#[cfg(feature = "uikit")]
pub mod chatview;
#[cfg(feature = "uikit")]
pub mod chatdesk;
#[cfg(feature = "uikit")]
pub mod modeltree;
#[cfg(feature = "uikit")]
pub mod modelpicker;
/// F-SDK-MP3 (lane mp3): the app's configuration of the model picker (kinds, groups, extra rows, overrides, several choice).
#[cfg(feature = "uikit")]
pub mod modelpickercfg;
/// F-SDK-7490n: the port behind the Manage models dialog and its in-memory fake.
#[cfg(feature = "uikit")]
pub mod modelmanage;
pub mod background;
/// F-SHELL-APPTREE: the running apps as a tree (Shift+Super), its keys, its chat tools. HOW TO REMOVE: delete `apptree.rs`, `apppreview.rs`, their tests and these lines.
pub mod apptree;
pub mod apppreview;
#[cfg(feature = "uikit")]
pub mod cx;
#[cfg(feature = "uikit")]
pub mod desktop;
pub mod event;
pub mod events;
pub mod geom;
pub mod gesture;
#[cfg(feature = "uikit")]
pub mod host;
pub mod lint;
pub mod path;
pub mod list;
pub mod fontmetrics;
pub mod pairs;
pub mod ports;
pub mod refresh;
#[cfg(feature = "uikit")]
pub mod raster;
pub mod size;
pub mod tokens;
pub mod typeface;
pub mod toolargs;
#[cfg(feature = "uikit")]
pub mod radio;
#[cfg(feature = "uikit")]
pub mod bgradio;
#[cfg(feature = "uikit")]
pub mod doctor;
#[cfg(feature = "uikit")]
pub mod linuxwin;
#[cfg(feature = "uikit")]
pub mod remotefiles;
#[cfg(feature = "uikit")]
pub mod remoteplace;
#[cfg(feature = "uikit")]
pub mod scan;
#[cfg(feature = "uikit")]
pub mod disks;
#[cfg(feature = "uikit")]
pub mod pdf;
pub mod pdftext;
#[cfg(feature = "uikit")]
pub mod lesson;
#[cfg(feature = "uikit")]
pub mod devtools;
pub mod runs;
pub mod flows;
#[cfg(feature = "uikit")]
pub mod graph;
#[cfg(feature = "uikit")]
pub mod graphview;
#[cfg(feature = "uikit")]
pub mod motion;
#[cfg(feature = "uikit")]
pub mod runlog;
#[cfg(feature = "uikit")]
pub mod usage;
#[cfg(feature = "uikit")]
pub mod widgets;
#[cfg(feature = "uikit")]
pub mod wire;
// shared widgets W10, W11, W13, W14 (rich text, context menu, table, path field)
#[cfg(feature = "uikit")]
pub mod ctxmenu;
#[cfg(feature = "uikit")]
pub mod dragshape;
#[cfg(feature = "uikit")]
pub mod polyshape;
#[cfg(feature = "uikit")]
pub mod jobsview;
pub mod installstrip;
#[cfg(feature = "uikit")]
pub mod pathfield;
/// F-SDK-9965: the picker view (one file the person chooses, handed to an app once; the app holds no home port).
#[cfg(feature = "uikit")]
pub mod pickfile;
#[cfg(feature = "uikit")]
pub mod richtext;
#[cfg(feature = "uikit")]
pub mod selecttext;
#[cfg(feature = "uikit")]
pub mod textsearch;
#[cfg(feature = "uikit")]
pub mod table;
// shared widgets, lane B (docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md section 3)
// icons are paths and need no pixel toolkit: `Canvas::icon` uses them, so the display-list-only build has them too
pub mod icons;
pub mod chaticons;
pub mod talesicons;
pub mod navicons;
#[cfg(feature = "uikit")]
pub mod formrows;
#[cfg(feature = "uikit")]
pub mod cards;
#[cfg(feature = "uikit")]
pub mod storetile;
#[cfg(feature = "uikit")]
pub mod statustile;
#[cfg(feature = "uikit")]
pub mod settingrows;
#[cfg(feature = "uikit")]
pub mod tabs;
#[cfg(feature = "uikit")]
pub mod toolbar;
#[cfg(feature = "uikit")]
pub mod effects;
#[cfg(feature = "uikit")]
pub mod skin;
#[cfg(feature = "uikit")]
pub mod stylesheet;
// F-SDK-3900: a skin text kept as one file in the profile, read at start, set by a tool that asks (lane V 2026-12-03)
#[cfg(feature = "uikit")]
pub mod skinfile;
#[cfg(feature = "uikit")]
pub mod dialogparts;
#[cfg(feature = "uikit")]
pub mod modal;
#[cfg(feature = "uikit")]
pub mod modalform;
#[cfg(feature = "uikit")]
pub mod multiline;
// F-SDK-7801: the visual order of a line with right-to-left letters, for the caret of MultiLine
#[cfg(feature = "uikit")]
pub(crate) mod multiline_bidi;
#[cfg(feature = "uikit")]
pub mod picker;
#[cfg(feature = "uikit")]
pub mod toast;

/// The SDK's own version: the traits and types above. Additive changes only; a breaking change is a new number and a fixture folder.
pub const UI_SDK_VERSION: u32 = 1;

#[cfg(all(test, feature = "uikit"))]
mod remoteplace_tests;
#[cfg(all(test, feature = "uikit"))]
mod raster_switch_tests;
#[cfg(test)]
mod objectplace_tests;
// the compat scanner (iyakki-core-api tests/compat_surfaces.rs) stops reading a file at the first plain `#[cfg(test)] mod`, so test modules sit below the versioned constants
#[cfg(test)]
mod placeport_tests;
pub use list::DISPLAY_LIST_VERSION;
/// Re-exported so an SDK app depends on this crate alone.
#[cfg(feature = "uikit")]
pub use iyakki_uikit::{look, skins, theme, wallpaper};

#[cfg(test)]
mod tests;
// the conformance harness: one contract per port, run against the fake here and the real port elsewhere (feature `conformance` for the crates that run the real side); after the version constant for the compat scan
#[cfg(any(test, feature = "conformance"))]
pub mod conformance;
// declared after the SDK's version constant: the compat scan stops at the first test module (compat_surfaces.rs)
#[cfg(test)]
mod storex_tests;
#[cfg(test)]
mod walk_tests;

#[cfg(test)]
mod slowtick_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(all(test, feature = "uikit"))]
mod filesview_tests;
#[cfg(all(test, feature = "uikit"))]
mod filesview_scope_tests;
#[cfg(all(test, feature = "uikit"))]
mod featuresview_tests;
#[cfg(all(test, feature = "uikit"))]
mod workview_tests;
#[cfg(all(test, feature = "uikit"))]
mod workpane_tests;
#[cfg(all(test, feature = "uikit"))]
mod agentinboxview_tests;
#[cfg(all(test, feature = "uikit"))]
mod featuremapview_tests;
#[cfg(all(test, feature = "uikit"))]
mod handsoffview_tests;
#[cfg(all(test, feature = "uikit"))]
mod phoneview_tests;
#[cfg(test)]
mod phone_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatview_phone_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatview_tool_line_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatview_question_tests;
#[cfg(all(test, feature = "uikit"))]
mod machinesview_tests;
#[cfg(test)]
mod hostswitch_tests;
#[cfg(all(test, feature = "uikit"))]
mod scrolltest_tests;
#[cfg(all(test, feature = "uikit"))]
mod scrollarea_tests;
#[cfg(all(test, feature = "uikit"))]
mod hover_tests;
#[cfg(all(test, feature = "uikit"))]
mod blur_outside_tests;
#[cfg(all(test, feature = "uikit"))]
mod apptool_hook_tests;
#[cfg(all(test, feature = "uikit"))]
mod keys_tests;
#[cfg(test)]
mod media_key_tests;
#[cfg(all(test, feature = "uikit"))]
mod refresh_tests;
#[cfg(all(test, feature = "uikit"))]
mod quiet_tick_tests;
#[cfg(test)]
mod listview_tests;
#[cfg(test)]
mod treeview_tests;
#[cfg(test)]
mod treeview_nav_tests;
#[cfg(all(test, feature = "uikit"))]
mod treeview_spacing_tests;
#[cfg(all(test, feature = "uikit"))]
mod audioview_tests;
#[cfg(all(test, feature = "uikit"))]
mod mediaview_tests;
#[cfg(all(test, feature = "uikit"))]
mod editorview_tests;
#[cfg(all(test, feature = "uikit"))]
mod terminalview_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatview_tests;
// Lane M7 (2026-12-03): the Model chip cut to half the row, its tooltip, the error chip, the toast and the row at the golden sizes
#[cfg(all(test, feature = "uikit"))]
mod chatview_model_chip_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatformat_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatview_rich_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatdesk_tests;
#[cfg(test)]
mod modeltree_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpicker_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpicker_close_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpicker_manage_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpicker_log_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpickercfg_tests;
// F-SDK-9925..9927 (lane PK1): the Recent group, the custom model id row and the Same as chat row (test first)
#[cfg(all(test, feature = "uikit"))]
mod modelpickercfg_pk1_tests;
#[cfg(test)]
mod chatview_keyless_tests;
#[cfg(test)]
mod background_tests;
#[cfg(test)]
mod apptree_tests;
#[cfg(test)]
mod apppreview_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatdesk_modes_tests;
#[cfg(all(test, feature = "uikit"))]
mod image_tests;
#[cfg(all(test, feature = "uikit"))]
mod pagemeasure_tests;
#[cfg(all(test, feature = "uikit"))]
mod fontmetrics_tests;
#[cfg(all(test, feature = "uikit"))]
mod cameraview_tests;
#[cfg(all(test, feature = "uikit"))]
mod stereoview_tests;
#[cfg(all(test, feature = "uikit"))]
mod graphview_tests;
#[cfg(all(test, feature = "uikit"))]
mod token_tests;
#[cfg(all(test, feature = "uikit"))]
mod type_tests;
#[cfg(all(test, feature = "uikit"))]
mod v3_tests;
// tests of the shared widgets, lane B
#[cfg(all(test, feature = "uikit"))]
mod widgetcheck_tests;
// lane CT1: the checkbox widget (widgets::check) and its tests
#[cfg(all(test, feature = "uikit"))]
mod checkbox_tests;
#[cfg(all(test, feature = "uikit"))]
mod field_caret_tests;
#[cfg(all(test, feature = "uikit"))]
mod ux_audit_tests;
#[cfg(all(test, feature = "uikit"))]
mod formrows_tests;
#[cfg(all(test, feature = "uikit"))]
mod modal_tests;
#[cfg(all(test, feature = "uikit"))]
mod modalform_tests;
#[cfg(all(test, feature = "uikit"))]
mod modalform_multi_tests;
#[cfg(all(test, feature = "uikit"))]
mod modalform_eye_tests;
#[cfg(all(test, feature = "uikit"))]
mod table_tone_tests;
#[cfg(all(test, feature = "uikit"))]
mod modalform_material_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_scrim_width_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_surface_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_border_tests;
// dialog anatomy, skins and themes (F-SDK-800 to 802)
#[cfg(all(test, feature = "uikit"))]
mod dialog_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_link_tests;
#[cfg(all(test, feature = "uikit"))]
mod material_dialog_tests;
#[cfg(all(test, feature = "uikit"))]
mod material_family_tests;
#[cfg(all(test, feature = "uikit"))]
mod material_controls_tests;
#[cfg(all(test, feature = "uikit"))]
mod skin_tests;
#[cfg(all(test, feature = "uikit"))]
mod tabs_tests;
#[cfg(all(test, feature = "uikit"))]
mod cards_tests;
#[cfg(all(test, feature = "uikit"))]
mod storetile_tests;
#[cfg(all(test, feature = "uikit"))]
mod settingrows_tests;
#[cfg(all(test, feature = "uikit"))]
mod statustile_tests;
#[cfg(all(test, feature = "uikit"))]
mod dropoverlay_tests;
#[cfg(all(test, feature = "uikit"))]
mod icons_tests;
#[cfg(all(test, feature = "uikit"))]
mod iconbar_tests;
#[cfg(all(test, feature = "uikit"))]
mod labicons_tests;
#[cfg(all(test, feature = "uikit"))]
mod splitview_tests;
#[cfg(all(test, feature = "uikit"))]
mod widget_pictures_tests;
#[cfg(all(test, feature = "uikit"))]
mod motion_tests;
// touch verification at SDK level (F-SDK-440 to 445): raw finger sequences through Host into every widget group
#[cfg(all(test, feature = "uikit"))]
mod touch_support_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_check_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_list_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_tabs_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_form_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_modal_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_scroll_tests;
// the picker, the multi-line input and the toasts (F-SDK-600 to 602)
#[cfg(all(test, feature = "uikit"))]
mod multiline_tests;
#[cfg(all(test, feature = "uikit"))]
mod picker_tests;
#[cfg(all(test, feature = "uikit"))]
mod toast_tests;
// F-SDK-602 second slice: toast action button, hold under the pointer, tooltip on keyboard focus (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod toast_more_tests;
// F-SDK-601 second slice: mouse drag selection and undo (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod multiline_more_tests;
// F-SDK-600 second slice: option groups in the picker (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod picker_more_tests;
// F-SDK-7800: drop-down and many-choice picker (lane J 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod picker_dropdown_tests;
// F-SDK-2493: a long form registers controls only where its window shows them (lane J 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod modalform_clip_tests;
// F-SDK-3900: the skin file in the profile (lane V 2026-12-03)
#[cfg(all(test, feature = "uikit"))]
mod skinfile_tests;
// F-SDK-7803: sideways scroll and column widths of the table (lane J 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod table_sideways_tests;
// F-SDK-620 second slice: quote and rule lines in the rich text (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod richtext_more_tests;
#[cfg(all(test, feature = "uikit"))]
mod richtext_table_tests;
#[cfg(all(test, feature = "uikit"))]
mod richtext_picture_tests;
#[cfg(all(test, feature = "uikit"))]
mod richtext_bidi_tests;
// F-SDK-624 (lane LE 2026-12-03): quote copy, right-to-left quotes, rules in right-to-left text, golden frames
#[cfg(all(test, feature = "uikit"))]
mod richtext_quote_tests;
// F-SDK-811: the full-screen top app bar of a Material dialog on a phone (lane LE 2026-12-03)
#[cfg(all(test, feature = "uikit"))]
mod modal_appbar_tests;
// F-SDK-740: a fling after the finger lifts (lane W6-1)
#[cfg(all(test, feature = "uikit"))]
mod fling_tests;
// F-SDK-623 third slice: file chooser UX (lane file-picker 2026-12-04)
#[cfg(all(test, feature = "uikit"))]
mod filepicker_ux_tests;
// the chooser's root folder and the rooted port (lane file-picker 2026-12-04)
#[cfg(all(test, feature = "uikit"))]
mod filepicker_root_tests;
// F-SDK-623 second slice: extension filters and save-as in the path field (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod pathfield_more_tests;
// F-SDK-622 second slice: more than one sort key and the hidden cells of a row (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod table_more_tests;
// F-SDK-814 second slice: the hover veil eases in (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod material_more_tests;
#[cfg(test)]
mod skin_dialog_keys_tests;
#[cfg(test)]
mod stylesheet_vars_tests;
#[cfg(test)]
mod stylesheet_media_tests;
#[cfg(test)]
mod stylesheet_radial_tests;
#[cfg(test)]
mod dialog_follow_tests;
// F-SDK-3904 second slice: Tab walks the links of a rich dialog body (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod dialog_link_keys_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_link_scroll_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_scroll_tests;
// F-SDK-3903 second slice: a plain icon call has the skin's icon weight (lane C 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod icons_more_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_picker_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_multiline_tests;
// tests of the rich text, context menu, table and path field widgets
#[cfg(all(test, feature = "uikit"))]
mod ctxmenu_tests;
// F-SDK-624: separators and sub-menus of the context menu (lane W4-W2 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod ctxmenu_sub_tests;
// F-SDK-7801: arrows, caret, selection and a press in a right-to-left run follow what is seen (lane W4-W2 2026-12-02)
#[cfg(all(test, feature = "uikit"))]
mod multiline_bidi_tests;
#[cfg(all(test, feature = "uikit"))]
mod multiline_cluster_tests;
#[cfg(all(test, feature = "uikit"))]
mod multiline_grapheme_tests;
pub(crate) mod graphemetable;
#[cfg(test)]
mod graphemetable_tests;
#[cfg(all(test, feature = "uikit"))]
mod multiline_visual_tests;
#[cfg(all(test, feature = "uikit"))]
mod dragshape_tests;
#[cfg(all(test, feature = "uikit"))]
mod polyshape_tests;
#[cfg(all(test, feature = "uikit"))]
mod jobsview_tests;
#[cfg(all(test, feature = "uikit"))]
mod jobs_tests;
#[cfg(test)]
mod portcalls_tests;
#[cfg(all(test, feature = "uikit"))]
mod pathfield_tests;
#[cfg(all(test, feature = "uikit"))]
mod pickfile_tests;
#[cfg(all(test, feature = "uikit"))]
mod richtext_tests;
#[cfg(all(test, feature = "uikit"))]
mod italic_tests;
#[cfg(test)]
mod second_walk_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_motion_tests;
#[cfg(all(test, feature = "uikit"))]
mod picker_defer_tests;
#[cfg(all(test, feature = "uikit"))]
mod table_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_w10_w14_tests;
// skin effects and the CSS-like skin text (F-SDK-806, F-SDK-807)
#[cfg(all(test, feature = "uikit"))]
mod effects_tests;
#[cfg(test)]
mod modalform_suggest_tests;
// F-SDK-9660: the searchable dropdown, the segmented switch and the number stepper of ModalForm
#[cfg(test)]
mod modalform_pick_tests;
#[cfg(test)]
mod chart_zone_tests;
// lane PK2: the picker's zone chips, the footer for hidden models, the agent's login button, the fit hint and the model id line
#[cfg(test)]
mod modelpicker_zones_tests;
// AG1 (2026-12-03): the smart-agent rows: a tap folds, the Use this agent button picks, the keys fold and choose
#[cfg(test)]
mod modelpicker_agent_tests;

#[cfg(test)]
mod browser_download_tests;

#[cfg(all(test, feature = "uikit"))]
mod chatview_select_tests;

#[cfg(all(test, feature = "uikit"))]
mod chatview_plain_select_tests;

#[cfg(all(test, feature = "uikit"))]
mod selecttext_multi_tests;

#[cfg(all(test, feature = "uikit"))]
mod textsearch_tests;

#[cfg(all(test, feature = "uikit"))]
mod chatview_picture_tests;

#[cfg(all(test, feature = "uikit"))]
mod chatview_toolpic_tests;

// kept at the end: the compat scan of this file stops at the first `#[cfg(test)]`, so a test module above `UI_SDK_VERSION` hides it
#[cfg(test)]
mod installstrip_tests;

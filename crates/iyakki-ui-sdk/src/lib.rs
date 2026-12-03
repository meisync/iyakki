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
pub mod assistant;
pub mod cameras;
#[cfg(feature = "uikit")]
pub mod camadmin;
#[cfg(feature = "uikit")]
pub mod cameraview;
pub mod canvas;
pub mod features;
pub mod handsoff;
#[cfg(feature = "uikit")]
pub mod handsoffview;
#[cfg(feature = "uikit")]
pub mod featuresview;
pub mod files;
pub mod places;
/// F-SDK-5900: a place behind a FilesPort (a server, a host folder, a mounted drive): read only, consent first. HOW to remove: delete `placeport.rs`,
/// `placeport_tests.rs` and these two lines.
pub mod placeport;
#[cfg(test)]
mod placeport_tests;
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
#[cfg(feature = "uikit")]
pub mod filesview;
#[cfg(feature = "uikit")]
pub mod listview;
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
pub mod assist;
#[cfg(feature = "uikit")]
pub mod recorder;
#[cfg(feature = "uikit")]
pub mod mine;
#[cfg(feature = "uikit")]
pub mod tales;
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
pub mod background;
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
pub mod doctor;
#[cfg(feature = "uikit")]
pub mod linuxwin;
#[cfg(feature = "uikit")]
pub mod remotefiles;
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
#[cfg(feature = "uikit")]
pub mod pathfield;
#[cfg(feature = "uikit")]
pub mod richtext;
#[cfg(feature = "uikit")]
pub mod selecttext;
#[cfg(feature = "uikit")]
pub mod table;
// shared widgets, lane B (docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md section 3)
// icons are paths and need no pixel toolkit: `Canvas::icon` uses them, so the display-list-only build has them too
pub mod icons;
#[cfg(feature = "uikit")]
pub mod formrows;
#[cfg(feature = "uikit")]
pub mod cards;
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
pub use list::DISPLAY_LIST_VERSION;
/// Re-exported so an SDK app depends on this crate alone.
#[cfg(feature = "uikit")]
pub use iyakki_uikit::{look, skins, theme, wallpaper};

#[cfg(test)]
mod tests;
// declared after the SDK's version constant: the compat scan stops at the first test module (compat_surfaces.rs)
#[cfg(test)]
mod storex_tests;
#[cfg(test)]
mod walk_tests;
#[cfg(test)]
mod setup_tests;
#[cfg(all(test, feature = "uikit"))]
mod filesview_tests;
#[cfg(all(test, feature = "uikit"))]
mod featuresview_tests;
#[cfg(all(test, feature = "uikit"))]
mod handsoffview_tests;
#[cfg(all(test, feature = "uikit"))]
mod scrolltest_tests;
#[cfg(all(test, feature = "uikit"))]
mod scrollarea_tests;
#[cfg(all(test, feature = "uikit"))]
mod hover_tests;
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
#[cfg(all(test, feature = "uikit"))]
mod chatformat_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatdesk_tests;
#[cfg(test)]
mod modeltree_tests;
#[cfg(all(test, feature = "uikit"))]
mod modelpicker_tests;
#[cfg(test)]
mod background_tests;
#[cfg(all(test, feature = "uikit"))]
mod chatdesk_modes_tests;
#[cfg(all(test, feature = "uikit"))]
mod image_tests;
#[cfg(all(test, feature = "uikit"))]
mod cameraview_tests;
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
mod table_tone_tests;
#[cfg(all(test, feature = "uikit"))]
mod modalform_material_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_scrim_width_tests;
#[cfg(all(test, feature = "uikit"))]
mod dialog_surface_tests;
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
mod dropoverlay_tests;
#[cfg(all(test, feature = "uikit"))]
mod icons_tests;
#[cfg(all(test, feature = "uikit"))]
mod widget_pictures_tests;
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
mod richtext_bidi_tests;
// F-SDK-740: a fling after the finger lifts (lane W6-1)
#[cfg(all(test, feature = "uikit"))]
mod fling_tests;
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
mod multiline_visual_tests;
#[cfg(all(test, feature = "uikit"))]
mod dragshape_tests;
#[cfg(all(test, feature = "uikit"))]
mod polyshape_tests;
#[cfg(all(test, feature = "uikit"))]
mod jobsview_tests;
#[cfg(all(test, feature = "uikit"))]
mod pathfield_tests;
#[cfg(all(test, feature = "uikit"))]
mod richtext_tests;
#[cfg(all(test, feature = "uikit"))]
mod table_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_w10_w14_tests;
// skin effects and the CSS-like skin text (F-SDK-806, F-SDK-807)
#[cfg(all(test, feature = "uikit"))]
mod effects_tests;
#[cfg(test)]
mod modalform_suggest_tests;
#[cfg(test)]
mod chart_zone_tests;

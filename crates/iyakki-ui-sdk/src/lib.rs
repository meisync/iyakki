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
pub mod files;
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
#[cfg(feature = "uikit")]
pub mod dictate;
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
#[cfg(feature = "uikit")]
pub mod dialogparts;
#[cfg(feature = "uikit")]
pub mod modal;
#[cfg(feature = "uikit")]
pub mod modalform;
#[cfg(feature = "uikit")]
pub mod multiline;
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
mod scrolltest_tests;
#[cfg(all(test, feature = "uikit"))]
mod scrollarea_tests;
#[cfg(all(test, feature = "uikit"))]
mod hover_tests;
#[cfg(all(test, feature = "uikit"))]
mod apptool_hook_tests;
#[cfg(all(test, feature = "uikit"))]
mod keys_tests;
#[cfg(all(test, feature = "uikit"))]
mod refresh_tests;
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
#[cfg(all(test, feature = "uikit"))]
mod touch_picker_tests;
#[cfg(all(test, feature = "uikit"))]
mod touch_multiline_tests;
// tests of the rich text, context menu, table and path field widgets
#[cfg(all(test, feature = "uikit"))]
mod ctxmenu_tests;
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

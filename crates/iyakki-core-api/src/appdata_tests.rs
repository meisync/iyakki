//! F-SDK-9571: the app-data door of the Files facet: the defaults say there is no file browser, the word and the row count are checked the same way everywhere, and the rows keep their wire form.

use crate::files::{check_app_data_view, AppDataRow, AppDataUsage, Files, NoFiles, APP_DATA_VIEWS, MAX_APP_DATA_ROWS, NO_FILES};

#[test]
fn a_core_without_a_file_browser_refuses_the_app_data_calls_in_words() {
    assert_eq!(NoFiles.app_data_usage("ann").unwrap_err(), NO_FILES);
    assert_eq!(NoFiles.app_data_view("ann", "pictures", 10).unwrap_err(), NO_FILES);
}

#[test]
fn the_view_word_and_the_row_count_are_checked_before_anything_is_asked() {
    for w in APP_DATA_VIEWS {
        assert!(check_app_data_view(w, 1).is_ok() && check_app_data_view(w, MAX_APP_DATA_ROWS).is_ok(), "{w}");
    }
    for bad in ["", "Pictures", "../etc", "pictures ", "music"] {
        assert!(check_app_data_view(bad, 5).is_err(), "{bad:?}");
    }
    assert!(check_app_data_view("audio", 0).is_err());
    assert!(check_app_data_view("audio", MAX_APP_DATA_ROWS + 1).is_err());
}

#[test]
fn the_rows_cross_the_wire_as_they_are() {
    let u = AppDataUsage { app: "mail".into(), used: 3000, limit: Some(64 << 20) };
    let r = AppDataRow { app: "photos".into(), path: "/photo/a.jpg".into(), size: 10 };
    let back: AppDataUsage = serde_json::from_str(&serde_json::to_string(&u).unwrap()).unwrap();
    assert_eq!(back, u);
    let back: AppDataRow = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

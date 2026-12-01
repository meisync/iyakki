use crate::storex::*;

#[test]
fn the_arrangement_finds_titles_tags_and_groups_and_counts_tags() {
    let o = StoreOrg {
        groups: vec![OrgGroup { id: "g1".into(), name: "Work".into(), colour: 2, collapsed: false }],
        tags: vec![("skill:a".into(), vec!["x".into(), "y".into()]), ("skill:b".into(), vec!["x".into()])],
        alias: vec![("skill:a".into(), "Alpha".into())],
        assign: vec![("skill:a".into(), "g1".into())],
        view: "groups".into(),
    };
    assert_eq!(o.title("skill:a", "Real"), "Alpha");
    assert_eq!(o.title("skill:b", "Real"), "Real");
    assert_eq!(o.all_tags(), vec![("x".to_string(), 2), ("y".to_string(), 1)]);
    assert_eq!(o.haystack("skill:a"), "alpha x y work");
    assert!(o.group_of("skill:b").is_none());
    assert_eq!(clean_tag(" Big  Files, "), "big-files");
    assert_eq!(clean("a\u{7}  b", 10), "a b");
}

#[test]
fn only_a_job_that_reads_can_be_cancelled() {
    assert!(StoreJob::Refresh.cancellable() && StoreJob::Probe { address: String::new() }.cancellable());
    assert!(!StoreJob::UpdateAll.cancellable() && !StoreJob::ApplyUpdate { key: String::new() }.cancellable());
    assert!(!StoreJob::Refresh.label().is_empty());
}

#[test]
fn a_driver_installs_the_way_its_row_says() {
    let row = |from, installed| DriverRow { id: "x".into(), title: "X".into(), summary: String::new(), availability: String::new(), status: String::new(), detail: String::new(), installed, off: false, from, item: None, why: Vec::new() };
    assert!(row(DriverFrom::Catalog, false).can_install() && !row(DriverFrom::Catalog, true).can_install() && !row(DriverFrom::Info, false).can_install());
    assert_eq!(row(DriverFrom::Folder, false).install_label(), "Install from a folder");
}

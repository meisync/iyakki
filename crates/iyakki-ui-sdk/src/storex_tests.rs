use crate::storex::*;

#[test]
fn the_arrangement_finds_titles_tags_and_groups_and_counts_tags() {
    let o = StoreOrg {
        groups: vec![OrgGroup { id: "g1".into(), name: "Work".into(), colour: 2, collapsed: false }],
        tags: vec![("skill:a".into(), vec!["x".into(), "y".into()]), ("skill:b".into(), vec!["x".into()])],
        alias: vec![("skill:a".into(), "Alpha".into())],
        assign: vec![("skill:a".into(), "g1".into())],
        view: "groups".into(),
        order: vec![],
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
fn the_persons_order_sorts_a_group_and_leaves_the_rest_after_it() {
    let o = StoreOrg { order: vec![("g1".into(), vec!["b".into(), "gone".into(), "a".into()])], ..Default::default() };
    assert_eq!(o.arrange(Some("g1"), vec!["a".into(), "b".into(), "c".into()]), vec!["b", "a", "c"]);
    assert_eq!(o.arrange(None, vec!["x".into(), "y".into()]), vec!["x", "y"], "another group has no saved order");
}

#[test]
fn the_in_memory_store_places_an_item_before_another_and_nudges_it_inside_its_group() {
    use crate::store::{MemStore, StorePort};
    let mut p = MemStore::demo();
    p.create_group("Work").unwrap();
    let (a, b) = ("skill:meeting-notes".to_string(), "tool:pdf-merge".to_string());
    assert!(p.place_item(&a, "g9", "").unwrap_err().contains("no such group"));
    assert!(p.place_item("skill:nope", "g1", "").unwrap_err().contains("not in the catalogs"));
    p.place_item(&a, "g1", "").unwrap();
    p.place_item(&b, "g1", &a).unwrap();
    let o = p.org();
    assert_eq!(o.order, vec![("g1".to_string(), vec![b.clone(), a.clone()])]);
    assert_eq!(o.arrange(Some("g1"), vec![a.clone(), b.clone()]), vec![b.clone(), a.clone()]);
    assert_eq!(p.nudge_item(&b, &[b.clone(), a.clone()], -1).unwrap(), "It is first already.");
    assert_eq!(p.nudge_item(&b, &[b.clone(), a.clone()], 1).unwrap(), "Moved down.");
    assert_eq!(p.org().order, vec![("g1".to_string(), vec![a.clone(), b.clone()])]);
    assert!(p.nudge_item("x", &[a.clone()], 1).is_err());
    // out of every group: it keeps a place among the ungrouped
    p.place_item(&a, "", "").unwrap();
    let o = p.org();
    assert!(o.group_of(&a).is_none() && o.order.iter().any(|(g, v)| g == "-" && v == &vec![a.clone()]));
    assert!(!o.order.iter().any(|(g, v)| g == "g1" && v.contains(&a)));
}

#[test]
fn a_driver_installs_the_way_its_row_says() {
    let row = |from, installed| DriverRow { id: "x".into(), title: "X".into(), summary: String::new(), availability: String::new(), status: String::new(), detail: String::new(), installed, off: false, from, item: None, why: Vec::new() };
    assert!(row(DriverFrom::Catalog, false).can_install() && !row(DriverFrom::Catalog, true).can_install() && !row(DriverFrom::Info, false).can_install());
    assert_eq!(row(DriverFrom::Folder, false).install_label(), "Install from a folder");
}

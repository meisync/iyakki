//! Store -> Manage: the arrangement views (their ids as saved, their labels, the order they cycle in) and the colour of a group.
//! The row and review sentences need a store entry, which is tested with the store tiles; these are the pure parts.

use super::*;

#[test]
fn the_five_views_are_listed_in_the_order_the_chip_cycles_through() {
    assert_eq!(View::ALL, [View::Flat, View::Groups, View::Category, View::Kind, View::Source]);
}

#[test]
fn each_view_has_the_id_that_is_saved_and_reads_back_to_itself() {
    let ids: Vec<&str> = View::ALL.iter().map(|v| v.id()).collect();
    assert_eq!(ids, ["flat", "groups", "category", "kind", "source"]);
    for v in View::ALL {
        assert_eq!(View::from_id(v.id()), v);
    }
}

#[test]
fn a_saved_view_id_that_is_unknown_or_old_falls_back_to_none() {
    assert_eq!(View::from_id("tags"), View::Flat);
    assert_eq!(View::from_id(""), View::Flat);
    assert_eq!(View::from_id("Groups"), View::Flat);
}

#[test]
fn the_view_chip_goes_round_and_wraps_from_source_back_to_none() {
    assert_eq!(View::Flat.next(), View::Groups);
    assert_eq!(View::Groups.next(), View::Category);
    assert_eq!(View::Category.next(), View::Kind);
    assert_eq!(View::Kind.next(), View::Source);
    assert_eq!(View::Source.next(), View::Flat);
}


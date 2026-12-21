//! KI-45000: a long confirmation (the firewall question of a share) shows its whole sentence, wrapped, and never an ellipsis.
use super::*;

const LONG: &str = "p10share is shared, but the firewall blocks other devices from reaching it (port 8421). Open the firewall for shared folders on your local network? Only devices on your own network (not the internet) can then reach your shares.";

#[test]
fn a_long_confirmation_is_wrapped_whole_and_a_short_one_stays_a_headline() {
    let mut g = Gfx::new(1000, 600);
    let (lines, _, _) = confirm_lines(&mut g, LONG, 1.0, 490.0);
    let all = lines.join(" ");
    assert!(lines.len() > 2, "{lines:?}");
    assert!(all.contains("local network") && all.contains("not the internet"), "{all}");
    assert!(!all.contains('…'), "no ellipsis: {all}");
    assert_eq!(all, LONG, "nothing lost or changed");
    let (one, _, _) = confirm_lines(&mut g, "Delete this file?", 1.0, 490.0);
    assert_eq!(one, vec!["Delete this file?".to_string()]);
}

#[test]
fn the_card_for_a_long_text_is_taller_and_draws_without_panic() {
    let mut g = Gfx::new(1000, 600);
    render_confirm(&mut g, R::new(0.0, 0.0, 1000.0, 600.0), 1.0, LONG, "Open it");
}

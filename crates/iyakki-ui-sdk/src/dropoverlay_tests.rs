//! The drop overlay (F-SDK-921): the pane dims, a card says where a drop will go, nothing in it answers a tap.

use crate::list::Op;
use crate::widgetcheck_tests::*;
use crate::widgets::drop_overlay;

#[test]
fn the_overlay_says_where_the_drop_goes_dims_the_pane_and_takes_no_tap() {
    for (w, h, scale) in [(1280.0, 720.0, 1.0), (360.0, 740.0, 1.0), (360.0, 740.0, 3.0)] {
        let d = record(w, h, false, scale, &mut |c, th, m, r| drop_overlay(c, th, m, r, "your Uploads folder"));
        let words: Vec<&str> = d.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.as_str()) } else { None }).collect();
        assert!(words.join(" ").contains("Drop to import into your Uploads folder"), "{words:?}: the whole sentence, wrapped, nothing cut");
        assert!(words.join(" ").contains("linked read-only instead."), "{words:?}");
        assert!(d.ops.iter().any(|o| matches!(o, Op::Rect(r, c) if r.w == w && r.h == h && c[3] > 0 && c[3] < 255)), "the whole pane is dimmed");
        assert!(!d.ops.iter().any(|o| matches!(o, Op::Hit(..))), "the overlay registers no control: the drag is the host's");
        // every word starts inside the pane
        for o in &d.ops {
            if let Op::Text { x, text, .. } = o {
                assert!(*x >= -0.5 && *x <= w + 0.5, "`{text}` starts at {x} in a pane {w} wide");
            }
        }
    }
}

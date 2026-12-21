//! A split view: the controls in a column on the left (30% of the width), the result in an area on the right (70%) that shows it at its own proportions. A
//! narrow window (a phone, a small tile) stacks the two, controls on top. Used by every tab of the LAB app (row F-LAB-07); any app can use it.

use crate::geom::Rect;
use crate::canvas::contain;

/// The share of the width (without the gap) the controls get when the two sit side by side.
pub const CONTROLS_SHARE: f32 = 0.3;
/// Narrower than this (logical width) the two stack.
pub const STACK_BELOW: f32 = 700.0;

/// Where the two parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitLayout {
    /// The controls: the left column, or the top part when stacked.
    pub controls: Rect,
    /// The result: the right area, or the part under the controls when stacked.
    pub media: Rect,
    pub stacked: bool,
}

/// Lay out `area` with `gap` between the parts. Side by side both are as tall as `area`; stacked the controls take `controls_h` (limited to the area) and the
/// result the rest.
pub fn split_view(area: Rect, gap: f32, controls_h: f32) -> SplitLayout {
    if area.w < STACK_BELOW {
        let (controls, rest) = area.split_top(controls_h);
        let (_, media) = rest.split_top(gap);
        return SplitLayout { controls, media, stacked: true };
    }
    let (controls, rest) = area.split_left((area.w - gap).max(0.0) * CONTROLS_SHARE);
    let (_, media) = rest.split_left(gap);
    SplitLayout { controls, media, stacked: false }
}

/// The part of `area` a picture of `w` by `h` takes: whole, centred, never stretched.
pub fn fit_picture(area: Rect, w: u32, h: u32) -> Rect {
    contain(area, w, h)
}

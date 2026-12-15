//! The graph model of the SDK's graph widget ([`crate::graphview::GraphView`], F-SDK-3000): boxes with names, arrows between them, a camera (where
//! the pane looks and how far in), a tidy layout and the rules for a new arrow. Plain data and arithmetic only: no drawing, no clock, no I/O, so a
//! test runs it without a screen and a WASM tile carries it unchanged.
//!
//! Positions are in graph units (the numbers a flow keeps for each box); the view turns them into pixels with the camera and the person's text size.

use crate::cards::Tone;

/// The most boxes and arrows a graph holds (more are refused by [`Graph::set`] with a sentence, never cut).
pub const MAX_NODES: usize = 200;
pub const MAX_EDGES: usize = 400;

/// A box is this wide and this high in graph units; the layers of a tidy layout are this far apart.
pub const NODE_W: f32 = 170.0;
pub const NODE_H: f32 = 54.0;
pub const GAP_X: f32 = 50.0;
pub const GAP_Y: f32 = 50.0;

/// The camera can zoom between these two.
pub const ZOOM_MIN: f32 = 0.3;
pub const ZOOM_MAX: f32 = 2.5;
/// One zoom step multiplies or divides the zoom by this.
pub const ZOOM_STEP: f32 = 1.25;

/// One box of a graph.
#[derive(Clone, Debug, PartialEq)]
pub struct GNode {
    pub id: String,
    pub title: String,
    /// A second, smaller line (the kind of step, its state).
    pub sub: String,
    pub x: f32,
    pub y: f32,
    /// How the box is coloured (a step that failed is `Err`, one that runs is `Accent`).
    pub tone: Tone,
}

impl GNode {
    pub fn new(id: &str, title: &str, sub: &str, x: f32, y: f32) -> GNode {
        GNode { id: id.into(), title: title.into(), sub: sub.into(), x, y, tone: Tone::Neutral }
    }
}

/// One arrow, from the bottom of one box to the top of another.
#[derive(Clone, Debug, PartialEq)]
pub struct GEdge {
    pub from: String,
    pub to: String,
    /// A word on the arrow (a condition); empty for none.
    pub label: String,
    /// Work is going along this arrow now: it is drawn dashed and the dashes move (unless the Look asks for no motion).
    pub live: bool,
}

impl GEdge {
    pub fn new(from: &str, to: &str) -> GEdge {
        GEdge { from: from.into(), to: to.into(), label: String::new(), live: false }
    }
}

/// Where the pane looks: the graph point in the middle of it and how far in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub cx: f32,
    pub cy: f32,
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera { cx: 0.0, cy: 0.0, zoom: 1.0 }
    }
}

impl Camera {
    pub fn zoomed(self, factor: f32) -> Camera {
        let z = if factor.is_finite() { (self.zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX) } else { self.zoom };
        Camera { zoom: z, ..self }
    }
}

/// The boxes and arrows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub nodes: Vec<GNode>,
    pub edges: Vec<GEdge>,
}

impl Graph {
    /// Take a new picture of the graph; a graph over the limits, with two boxes of one id or an arrow to a box that is not there is refused.
    pub fn set(&mut self, nodes: Vec<GNode>, edges: Vec<GEdge>) -> Result<(), String> {
        if nodes.len() > MAX_NODES {
            return Err(format!("A graph shows {MAX_NODES} boxes at most; this one has {}.", nodes.len()));
        }
        if edges.len() > MAX_EDGES {
            return Err(format!("A graph shows {MAX_EDGES} arrows at most; this one has {}.", edges.len()));
        }
        let mut ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err("Two boxes have the same id.".into());
        }
        if let Some(e) = edges.iter().find(|e| ids.binary_search(&e.from.as_str()).is_err() || ids.binary_search(&e.to.as_str()).is_err()) {
            return Err(format!("An arrow goes from {} to {}, and one of them is not in the graph.", e.from, e.to));
        }
        self.nodes = nodes;
        self.edges = edges;
        Ok(())
    }

    pub fn node(&self, id: &str) -> Option<&GNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Whether an arrow from `from` to `to` may be added: both boxes exist, they differ and no arrow joins them that way already.
    pub fn check_edge(&self, from: &str, to: &str) -> Result<(), String> {
        if self.node(from).is_none() || self.node(to).is_none() {
            return Err("Both ends of an arrow must be boxes of the graph.".into());
        }
        if from == to {
            return Err("A box cannot point to itself.".into());
        }
        if self.edges.iter().any(|e| e.from == from && e.to == to) {
            return Err("These two boxes are joined already.".into());
        }
        if self.edges.len() >= MAX_EDGES {
            return Err(format!("A graph holds {MAX_EDGES} arrows at most."));
        }
        Ok(())
    }

    /// The box that Tab goes to after `id` (the next in the list, round the end); the first when `id` is none or gone.
    pub fn next_after(&self, id: Option<&str>, back: bool) -> Option<&str> {
        if self.nodes.is_empty() {
            return None;
        }
        let at = id.and_then(|i| self.nodes.iter().position(|n| n.id == i));
        let n = self.nodes.len();
        let to = match (at, back) {
            (None, _) => 0,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        Some(self.nodes[to].id.as_str())
    }

    /// The box nearest to the one in a direction (an arrow key walks the graph): the nearest box whose middle lies that way, if any.
    pub fn neighbour(&self, id: &str, dx: f32, dy: f32) -> Option<&str> {
        let from = self.node(id)?;
        self.nodes
            .iter()
            .filter(|n| n.id != id)
            .filter(|n| {
                let (ox, oy) = (n.x - from.x, n.y - from.y);
                (dx != 0.0 && ox * dx > 0.0 && ox.abs() >= oy.abs()) || (dy != 0.0 && oy * dy > 0.0 && oy.abs() >= ox.abs())
            })
            .min_by(|a, b| {
                let d = |n: &GNode| (n.x - from.x).powi(2) + (n.y - from.y).powi(2);
                d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|n| n.id.as_str())
    }

    /// The smallest rectangle that holds every box: `(x0, y0, x1, y1)` in graph units, none for an empty graph.
    pub fn extent(&self) -> Option<(f32, f32, f32, f32)> {
        let first = self.nodes.first()?;
        let mut r = (first.x, first.y, first.x + NODE_W, first.y + NODE_H);
        for n in &self.nodes {
            r = (r.0.min(n.x), r.1.min(n.y), r.2.max(n.x + NODE_W), r.3.max(n.y + NODE_H));
        }
        Some(r)
    }

    /// A camera that shows the whole graph in a pane of `w` by `h` pixels at `px` pixels per graph unit at zoom 1, with a margin.
    pub fn fit_camera(&self, w: f32, h: f32, px: f32) -> Camera {
        let Some((x0, y0, x1, y1)) = self.extent() else { return Camera::default() };
        let (gw, gh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let z = (w / (gw * px) * 0.9).min(h / (gh * px) * 0.9).clamp(ZOOM_MIN, 1.0);
        Camera { cx: (x0 + x1) / 2.0, cy: (y0 + y1) / 2.0, zoom: z }
    }

    /// Where each box would sit in a tidy layout: a box goes one layer below the deepest box that points to it, the layers are rows, the boxes of
    /// a row side by side in the order of the list. A loop is cut where it comes back (the layer of a box never passes the number of boxes).
    pub fn tidy(&self) -> Vec<(String, f32, f32)> {
        let n = self.nodes.len();
        let index = |id: &str| self.nodes.iter().position(|x| x.id == id);
        let mut layer = vec![0usize; n];
        for _ in 0..n {
            let mut changed = false;
            for e in &self.edges {
                if let (Some(a), Some(b)) = (index(&e.from), index(&e.to)) {
                    if layer[b] < layer[a] + 1 && layer[a] + 1 < n {
                        layer[b] = layer[a] + 1;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let mut seen = vec![0usize; n.max(1)];
        let mut out = Vec::with_capacity(n);
        for (i, node) in self.nodes.iter().enumerate() {
            let col = seen[layer[i]];
            seen[layer[i]] += 1;
            out.push((node.id.clone(), col as f32 * (NODE_W + GAP_X), layer[i] as f32 * (NODE_H + GAP_Y)));
        }
        out
    }

    /// Whether two or more boxes sit on the same spot (a flow whose boxes were never placed): a tidy layout is due.
    pub fn stacked(&self) -> bool {
        self.nodes.iter().enumerate().any(|(i, a)| self.nodes.iter().skip(i + 1).any(|b| (a.x - b.x).abs() < 1.0 && (a.y - b.y).abs() < 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Graph {
        let mut g = Graph::default();
        g.set(vec![GNode::new("a", "A", "", 0.0, 0.0), GNode::new("b", "B", "", 0.0, 100.0), GNode::new("c", "C", "", 200.0, 100.0)], vec![GEdge::new("a", "b"), GEdge::new("a", "c")]).unwrap();
        g
    }

    #[test]
    fn a_graph_over_the_limits_or_with_a_dangling_arrow_is_refused_in_words() {
        let mut g = Graph::default();
        let many: Vec<GNode> = (0..=MAX_NODES).map(|i| GNode::new(&format!("n{i}"), "x", "", 0.0, 0.0)).collect();
        assert!(g.set(many, vec![]).unwrap_err().contains("200 boxes"));
        assert!(g.set(vec![GNode::new("a", "A", "", 0.0, 0.0), GNode::new("a", "B", "", 0.0, 0.0)], vec![]).unwrap_err().contains("same id"));
        assert!(g.set(vec![GNode::new("a", "A", "", 0.0, 0.0)], vec![GEdge::new("a", "zz")]).unwrap_err().contains("not in the graph"));
        let edges: Vec<GEdge> = (0..=MAX_EDGES).map(|_| GEdge::new("a", "a")).collect();
        assert!(g.set(vec![GNode::new("a", "A", "", 0.0, 0.0)], edges).unwrap_err().contains("400 arrows"));
        assert!(g.nodes.is_empty(), "a refused picture changes nothing");
    }

    #[test]
    fn a_new_arrow_needs_two_different_boxes_and_is_not_made_twice() {
        let g = three();
        assert!(g.check_edge("b", "c").is_ok());
        assert!(g.check_edge("a", "b").unwrap_err().contains("joined already"));
        assert!(g.check_edge("a", "a").unwrap_err().contains("itself"));
        assert!(g.check_edge("a", "zz").unwrap_err().contains("Both ends"));
    }

    #[test]
    fn tidy_puts_each_box_one_row_below_the_boxes_that_point_to_it_and_survives_a_loop() {
        let g = three();
        let t = g.tidy();
        assert_eq!((t[0].1, t[0].2), (0.0, 0.0));
        assert_eq!(t[1].2, NODE_H + GAP_Y);
        assert_eq!(t[2].2, NODE_H + GAP_Y);
        assert!(t[2].1 > t[1].1, "side by side in the list's order");
        let mut l = Graph::default();
        l.set(vec![GNode::new("a", "A", "", 0.0, 0.0), GNode::new("b", "B", "", 0.0, 0.0)], vec![GEdge::new("a", "b"), GEdge::new("b", "a")]).unwrap();
        assert_eq!(l.tidy().len(), 2, "a loop does not hang the layout");
        assert!(l.stacked() && !three().stacked());
    }

    #[test]
    fn the_camera_fits_the_graph_and_keeps_its_zoom_between_the_limits() {
        let g = three();
        let c = g.fit_camera(400.0, 300.0, 1.0);
        assert!(c.zoom <= 1.0 && c.zoom >= ZOOM_MIN);
        let (x0, _, x1, _) = g.extent().unwrap();
        assert_eq!(c.cx, (x0 + x1) / 2.0);
        assert_eq!(Camera::default().zoomed(100.0).zoom, ZOOM_MAX);
        assert_eq!(Camera::default().zoomed(0.0001).zoom, ZOOM_MIN);
        assert_eq!(Camera::default().zoomed(f32::NAN).zoom, 1.0);
        assert_eq!(Graph::default().fit_camera(100.0, 100.0, 1.0), Camera::default());
    }

    #[test]
    fn the_keys_walk_the_boxes_in_order_and_by_direction() {
        let g = three();
        assert_eq!(g.next_after(None, false), Some("a"));
        assert_eq!(g.next_after(Some("c"), false), Some("a"), "round the end");
        assert_eq!(g.next_after(Some("a"), true), Some("c"));
        assert_eq!(g.neighbour("a", 0.0, 1.0), Some("b"), "down from a is the nearer of b and c");
        assert_eq!(g.neighbour("b", 1.0, 0.0), Some("c"));
        assert_eq!(g.neighbour("a", 0.0, -1.0), None);
        assert_eq!(Graph::default().next_after(None, false), None);
    }
}

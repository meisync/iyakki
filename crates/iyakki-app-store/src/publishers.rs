//! The Publishers page of STORE (row F-SDK-1562): who the catalogs' items come from, how far each is vouched for and how many apps they have. A tap or Enter on a publisher goes to
//! Discover with only their apps shown (the Publisher chip clears it). Read-only: the page changes nothing.

use super::*;

impl StoreApp {
    pub(crate) fn rebuild_publishers(&mut self) {
        let rows: Vec<Item> = self
            .publishers
            .iter()
            .map(|p| {
                let sub = [p.trust.label().to_string(), format!("{} app{}", p.apps, if p.apps == 1 { "" } else { "s" }), p.url.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                Item::new(&p.id, &p.name).with_sub(&sub)
            })
            .collect();
        self.pub_list.set_items(rows);
    }

    pub(crate) fn publishers_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.pub_list.pick.filter().is_empty() {
                    return Flow::Back;
                }
                self.pub_list.pick.set_filter("");
            }
            UiEvent::Action(a) if self.pub_list.owns(*a) => {
                self.pub_list.action(*a);
                self.open_publisher();
            }
            UiEvent::Wheel(n) => {
                self.pub_list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                self.pub_list.gesture(g);
            }
            UiEvent::Text(t) => self.pub_list.text(t),
            UiEvent::Key(k) => {
                self.pub_list.key(*k);
                self.open_publisher();
            }
            _ => {}
        }
        Flow::Stay
    }

    /// Show only the apps of the publisher that was chosen, on Discover.
    fn open_publisher(&mut self) {
        let Some(id) = self.pub_list.take_activated() else { return };
        let Some(p) = self.publishers.iter().find(|p| p.id == id).cloned() else { return };
        self.publisher_pick = Some(p.name);
        self.show_section(Section::Discover);
        self.rebuild_list();
    }

    pub(crate) fn draw_publishers_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, now_ms: u64) {
        let (w, h) = c.size();
        let mut cc = HitClip::over(c, PageView { w, top: 0.0, h }, m.min_target());
        if self.publishers.is_empty() {
            para(&mut cc, th, m, area.x, area.y, area.w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "No publishers yet. Publishers appear when a catalog lists their apps.");
            return;
        }
        self.pub_list.clock_ms = now_ms;
        self.pub_list.draw(&mut cc, th, m, area);
    }
}

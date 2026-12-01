//! ListView (one and many choices) and TreeView.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{ListView, Select};
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::treeview::{Node, TreeView};

use super::{is_empty, is_long, is_many, is_one, items, Ctx, Demo, BASE};

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "listview" => Some(Box::new(ListDemo::new(Select::Single, state))),
        "listview_multi" => Some(Box::new(ListDemo::new(Select::Multi, state))),
        "treeview" => Some(Box::new(TreeDemo::new(state))),
        _ => None,
    }
}

struct ListDemo {
    list: ListView,
    /// The Search field was tapped: the on-screen keyboard is wanted until a row, Clear or Esc takes the keys back.
    searching: bool,
}

impl ListDemo {
    fn new(mode: Select, state: &str) -> ListDemo {
        let mut list = ListView::new(BASE, mode);
        list.set_items(items(state));
        ListDemo { list, searching: false }
    }

    fn report(&mut self, cx: &mut Ctx) {
        if let Some(id) = self.list.take_activated() {
            cx.say(format!("activated {id}"));
        }
        if self.list.take_changed() {
            let sel = self.list.selection();
            cx.say(format!("chosen {} of {}: {}", sel.len(), self.list.items().len(), sel.iter().take(4).cloned().collect::<Vec<_>>().join(", ")));
        }
    }
}

impl Demo for ListDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) => {
                self.searching = *a == BASE;
                self.list.action(*a)
            }
            UiEvent::Key(k) => {
                if *k == UiKey::Esc && self.list.pick.filter().is_empty() {
                    self.searching = false;
                }
                self.list.key(*k)
            }
            UiEvent::Text(t) => {
                self.list.text(t);
                true
            }
            UiEvent::Wheel(n) => {
                self.list.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.list.gesture(g),
            _ => false,
        };
        self.report(cx);
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.list.draw(c, th, m, area);
    }

    fn uses_esc(&self) -> bool {
        !self.list.pick.filter().is_empty()
    }

    fn wants_keyboard(&self) -> bool {
        self.searching
    }

    fn note(&self) -> String {
        format!("{} chosen, filter {:?}", self.list.selection().len(), self.list.pick.filter())
    }
}

fn tree(state: &str) -> Vec<Node> {
    if is_empty(state) {
        return Vec::new();
    }
    if is_one(state) {
        return vec![Node::leaf("only", "The only node")];
    }
    let long = is_long(state);
    let name = |s: &str| if long { format!("{s} - a long name that runs past the edge of the pane and keeps going and going") } else { s.to_string() };
    let mut roots = vec![
        Node::branch("docs", &name("Documents"), vec![
            Node::branch("docs/work", &name("Work"), vec![Node::leaf("docs/work/plan", &name("Plan.txt")).with_detail("4 KB"), Node::leaf("docs/work/budget", &name("Budget.csv")).with_detail("19 KB"), Node::branch("docs/work/old", &name("Old"), vec![Node::leaf("docs/work/old/a", &name("2019 report.pdf")), Node::leaf("docs/work/old/b", &name("2020 report.pdf"))])]),
            Node::branch("docs/home", &name("Home"), vec![Node::leaf("docs/home/recipe", &name("Recipe.md")), Node::leaf("docs/home/trip", &name("Trip.md"))]),
            Node::leaf("docs/readme", &name("Readme.md")),
        ]),
        Node::branch("pics", &name("Pictures"), vec![Node::leaf("pics/beach", &name("Beach.jpg")).with_detail("2 MB"), Node::leaf("pics/city", &name("City.jpg")).with_detail("3 MB")]),
        Node::leaf("todo", &name("To do")),
    ];
    if is_many(state) {
        for g in 0..8 {
            roots.push(Node::branch(&format!("g{g}"), &format!("Group {g}"), (0..8).map(|i| Node::leaf(&format!("g{g}/{i}"), &format!("Entry {g}.{i}"))).collect()));
        }
    }
    roots
}

struct TreeDemo {
    tree: TreeView,
    searching: bool,
}

impl TreeDemo {
    fn new(state: &str) -> TreeDemo {
        let mut tree = TreeView::new(BASE, Select::Single);
        tree.set_roots(tree_of(state));
        tree.expand("docs");
        TreeDemo { tree, searching: false }
    }
}

fn tree_of(state: &str) -> Vec<Node> {
    tree(state)
}

impl Demo for TreeDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) => {
                self.searching = *a == BASE;
                self.tree.action(*a)
            }
            UiEvent::Key(k) => {
                if *k == UiKey::Esc && self.tree.pick.filter().is_empty() {
                    self.searching = false;
                }
                self.tree.key(*k)
            }
            UiEvent::Text(t) => {
                self.tree.text(t);
                true
            }
            UiEvent::Wheel(n) => {
                self.tree.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.tree.gesture(g),
            _ => false,
        };
        if let Some(id) = self.tree.take_activated() {
            cx.say(format!("activated {id}"));
        }
        if matches!(ev, UiEvent::Key(UiKey::Right | UiKey::Left)) {
            if let Some(id) = self.tree.cursor_id() {
                cx.say(format!("cursor {id}, open {}", self.tree.is_open(&id)));
            }
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.tree.draw(c, th, m, area);
    }

    fn uses_esc(&self) -> bool {
        !self.tree.pick.filter().is_empty()
    }

    fn wants_keyboard(&self) -> bool {
        self.searching
    }

    fn note(&self) -> String {
        format!("{} rows shown", self.tree.rows().len())
    }
}

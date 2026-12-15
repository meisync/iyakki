//! Table.

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Select;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::table::{Column, Row, Table};
use iyakki_ui_sdk::theme::Theme;

use super::{is_empty, is_long, is_one, Ctx, Demo, BASE, LONG_TEXT};

/// The widths of the four columns (a weight, then text sizes).
const WIDTHS: [f32; 4] = [3.0, 7.0, 6.0, 9.0];

pub fn make(id: &str, state: &str) -> Option<Box<dyn Demo>> {
    match id {
        "table" => Some(Box::new(TableDemo::new(state))),
        _ => None,
    }
}

const NAMES: [&str; 10] = ["Backup.tar", "Holiday.jpg", "Budget.csv", "Notes.md", "Song.mp3", "Report.pdf", "Letter.txt", "Movie.webm", "Archive.zip", "Slides.odp"];
const KINDS: [&str; 5] = ["Archive", "Picture", "Sheet", "Text", "Audio"];

struct TableDemo {
    table: Table,
}

impl TableDemo {
    fn new(state: &str) -> TableDemo {
        let cols = vec![
            Column::weight("name", "Name", WIDTHS[0]).priority(0),
            Column::fixed("kind", "Kind", WIDTHS[1]).priority(2),
            Column::fixed("size", "Size", WIDTHS[2]).right().priority(1),
            Column::fixed("when", "Changed", WIDTHS[3]).priority(3),
        ];
        let mut table = Table::new(BASE, Select::Single, cols);
        let make = |i: usize| {
            let name = if is_long(state) { format!("{} - {LONG_TEXT}", NAMES[i % NAMES.len()]) } else if i < NAMES.len() { NAMES[i].to_string() } else { format!("{} ({})", NAMES[i % NAMES.len()], i / NAMES.len() + 1) };
            let size = format!("{}", 100 + i * 37 % 900);
            let when = format!("2026-11-{:02}", 1 + i % 27);
            Row::new(&format!("r{i}"), &[&name, KINDS[i % KINDS.len()], &size, &when]).action("open", "Open").danger_action("delete", "Delete")
        };
        let rows: Vec<Row> = if is_empty(state) {
            Vec::new()
        } else if is_one(state) {
            vec![make(0)]
        } else {
            (0..40).map(make).collect()
        };
        table.set_rows(rows);
        TableDemo { table }
    }
}

impl Demo for TableDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        let used = match ev {
            UiEvent::Action(a) => self.table.action(*a),
            UiEvent::Key(k) => self.table.key(*k),
            UiEvent::Wheel(n) => {
                self.table.wheel(*n);
                true
            }
            UiEvent::Gesture(g) => self.table.gesture(g),
            _ => false,
        };
        if let Some(id) = self.table.take_activated() {
            cx.say(format!("row {id} activated"));
        }
        if let Some((row, action)) = self.table.take_row_action() {
            cx.say(format!("row action {action} on {row}"));
        }
        if let Some((col, dir)) = self.table.take_sorted() {
            cx.say(format!("sorted by {col}, {}", dir.name()));
        }
        used
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, _cx: &UiCx) {
        self.table.draw(c, th, m, area);
    }

    fn note(&self) -> String {
        match self.table.sort_state() {
            Some((c, d)) => format!("sorted by {c}, {}", d.name()),
            None => "not sorted".into(),
        }
    }
}

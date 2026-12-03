//! The catalogue of the bench: every component with its group, the states a person can reach and the checklist of manual steps, and the marks the
//! tester gives (Works, Broken, Skip) kept as one short text through the port.

use std::collections::BTreeMap;

/// The groups of the list on the left, in order. `Results` holds the Summary and the Reports pages.
pub const GROUPS: [&str; 12] = ["Lists and trees", "Scrolling and gestures", "Forms", "Dialogs", "Choosers", "Text", "Feedback", "Tables", "Files", "Embedded views", "Input diagnostics", "Results"];

/// The states a component may show; each component names the ones that mean something for it.
pub const EMPTY: &str = "Empty";
pub const ONE: &str = "One item";
pub const MANY: &str = "Many items";
pub const LONG: &str = "Long text";
pub const DISABLED: &str = "Disabled";
pub const ERROR: &str = "Error";
pub const BUSY: &str = "Busy";
pub const NORMAL: &str = "Normal";
pub const GRID: &str = "Theme x skin grid";
pub const EFFECTS: &str = "Effects sheet";

pub struct Component {
    pub id: &'static str,
    pub title: &'static str,
    pub group: usize,
    pub states: &'static [&'static str],
    /// What to try: 3 to 8 concrete manual steps.
    pub steps: &'static [&'static str],
}

/// The ids of the two pages that are not components.
pub const SUMMARY: &str = "summary";
pub const REPORTS: &str = "reports";

macro_rules! c {
    ($id:expr, $title:expr, $g:expr, [$($s:expr),*], [$($step:expr),+ $(,)?]) => {
        Component { id: $id, title: $title, group: $g, states: &[$($s),*], steps: &[$($step),+] }
    };
}

pub const COMPONENTS: &[Component] = &[
    c!("listview", "ListView (one choice)", 0, [MANY, ONE, EMPTY, LONG], [
        "Tap a row: it is marked and the event log says the row was activated.",
        "Press Down and Up: the cursor moves and stays in view; Enter chooses the row.",
        "Type a few letters (or tap Search first): only matching rows stay; Esc or Clear brings them all back.",
        "Drag the rows with a finger, turn the wheel: the list scrolls and never past the first or last row.",
        "Switch to Long text: a long label is cut with an ellipsis, never over the next row.",
        "Switch to Empty: the list says there is nothing, and Search still takes text.",
    ]),
    c!("listview_multi", "ListView (many choices)", 0, [MANY, ONE, EMPTY], [
        "Tap three rows: each gets a check mark and the count line says 3 chosen.",
        "Tap All, then None: every row is chosen, then none.",
        "Press Space on the cursor row: its check flips.",
        "Search for a word, then tap All: only the rows shown are chosen.",
        "Scroll to the end with the wheel or a finger drag: chosen rows keep their checks.",
    ]),
    c!("treeview", "TreeView", 0, [MANY, ONE, EMPTY, LONG], [
        "Tap the arrow of a branch: it opens and closes, the cursor row follows.",
        "Press Right on a closed branch (opens), Right again (first child), Left (back to the parent).",
        "Type a name that is deep in the tree: the branches on the way open by themselves; Clear closes them again.",
        "Tap a leaf: the event log says it was activated.",
        "Scroll the rows with the wheel or a finger drag.",
    ]),
    c!("scrollarea", "ScrollArea", 1, [MANY, ONE, LONG], [
        "Turn the wheel over the content: it moves one row a notch and stops at both ends.",
        "Drag the content with a finger (or the mouse on the bar): it follows the finger.",
        "Tap the empty part of the scroll bar above and below the thumb: the content pages.",
        "Press Up, Down, PageUp, PageDown, Home and End: the content moves as you expect.",
        "Tap a button inside the content after scrolling: the right button answers (see the event log).",
    ]),
    c!("gesture_pad", "Gestures (tap, press, drag, swipe, pinch)", 1, [NORMAL], [
        "Tap the pad once: a tap with coordinates is logged, no drag.",
        "Press and hold for half a second without moving: a long press is logged.",
        "Drag across the pad: a drag start, drags with the distance, a drag end.",
        "Swipe quickly left, right, up and down: a swipe in that direction is logged.",
        "Pinch with two fingers (touch only): a pinch with a scale, then a pinch end.",
        "Press and move less than ten units: it is still a tap, not a drag.",
    ]),
    c!("refresh", "Refresh heartbeat", 1, [NORMAL, BUSY], [
        "Watch the counter: the host's refresh arrives about once a second, never faster than four times a second.",
        "Switch the pane away (another page) and back: the counter keeps its place and starts counting again.",
        "Tap Ask now: the refresh counter does not jump (a refresh is the host's, not the app's).",
        "Leave it a minute: the time between two refreshes stays steady.",
    ]),
    c!("formrows", "Form rows (switch, check, radio, slider, stepper)", 2, [NORMAL, DISABLED, ERROR, LONG], [
        "Tap the switch and the check box: each flips and the log says which row changed.",
        "Tap each option of the radio group: only one stays chosen.",
        "Drag the slider and tap the track: the value follows; the arrow keys move it by one step.",
        "Tap plus and minus of the stepper until it stops at its smallest and largest value.",
        "Switch to Disabled: no row answers a tap or a key.",
        "Switch to Error: the red line is under the row, readable at every text size.",
        "Press Tab and Shift+Tab: the focus walks the rows in order.",
    ]),
    c!("tabs", "Tab strip and segmented control", 2, [NORMAL, MANY, LONG], [
        "Tap each tab: the chosen one is marked and the log says its number.",
        "Press Left and Right on the strip: the chosen tab moves and wraps.",
        "Switch to Many tabs: they stay inside the width (they scroll or shrink, never over each other).",
        "Switch to Long text: a long label is cut, the tab is still as high as a finger.",
    ]),
    c!("dialog", "Dialog (notice, confirm, danger)", 3, [NORMAL, LONG], [
        "Open the notice: OK closes it.",
        "Open the confirm: the keyboard is on the main button; Enter confirms, Esc cancels.",
        "Open the danger confirm: the keyboard starts on Cancel so a stray Enter destroys nothing.",
        "Tap outside the dialog (the backdrop): it does not close by itself.",
        "Switch to Long text: the message wraps and the buttons are still all on screen.",
        "Press Tab and the arrow keys: the focus walks the buttons.",
    ]),
    c!("dialogs", "Dialogs of three regions (footers, sizes, skins)", 3, [NORMAL, GRID, LONG, EFFECTS], [
        "Open each footer preset (OK, Yes / No, Save / Cancel, Confirm / Cancel, Close, Delete / Keep): the cancel or secondary button is on the left, the main one on the right, and the log says which id answered.",
        "Press Enter in each: the main button answers. Press Esc: the cancel (or the No, or the only button) answers. In the danger one a stray Enter answers Keep, never Delete. Tab and Shift+Tab walk the buttons and wrap.",
        "Open Small, Medium, Large and Sheet: each is wider than the one before; on a narrow pane the sheet fills the pane from top to bottom.",
        "Open Busy: the buttons are dimmed, a line says what is going on, Enter, Esc and the close button do nothing; after three seconds they work again. Open Error line: a red line is above the buttons.",
        "Open Long title: the title is cut with three dots and the full title is the name read out by the screen reader. Open Tall body and turn the wheel or drag with a finger: the body scrolls while the title and the buttons stay put.",
        "Open Form body: Tab walks the fields, Enter on the last field presses Save, a wrong number keeps the dialog open with its error line. Open By hand: tick do not ask again and press Delete: the log says the box was ticked.",
        "In Options choose each Skin (Classic, Compact, Futuristic) and each Theme (Dark, Light, High contrast, Dusk custom): every dialog changes at once, nothing restarts, nothing is cut off. Then switch the state to Theme x skin grid: all six footers in every theme with every skin are shown in one scrolling page; read each caption. Then switch to Effects sheet: the same controls drawn in the classic skin, the futuristic skin and a skin read from the CSS-like text shown at the bottom; move the pointer over a button: in the futuristic skin it glows and eases in over a fraction of a second, in the classic skin nothing changes, and with reduced motion or High contrast nothing eases.",
        "Set the text to 3x and the width to Small (320): no title, button or line is cut off or lies outside the panel.",
    ]),
    c!("modalform", "Modal form (text, secret, path, number, choice)", 3, [NORMAL, ERROR, LONG], [
        "Open the form and type in the first field: the text appears and the log counts the characters.",
        "Type in the secret field: only bullets show, and the event log never shows what you typed.",
        "Leave the required field empty and press Save: the form refuses and says which field.",
        "Type a number outside the allowed range: the field is refused with a sentence.",
        "Use the arrows of the choice field: the options cycle.",
        "Press Tab and Shift+Tab: the focus walks the fields; Esc cancels.",
        "Paste text into a field (Ctrl+V or the paste of the on-screen keyboard): it arrives as one text event.",
    ]),
    c!("ctxmenu", "Context menu", 3, [NORMAL, DISABLED, MANY], [
        "Press and hold on the sample panel (touch), or tap Open menu: the menu opens next to the finger or in the middle.",
        "Tap an item: its id is logged and the menu closes.",
        "Press Down, Up and Enter in the open menu: the cursor walks and Enter chooses.",
        "Tap outside the menu: it closes without choosing.",
        "Switch to Disabled items: a grey item does not answer.",
        "Open the menu near the right and the bottom edge: it stays inside the pane.",
    ]),
    c!("picker", "Picker (drop-down with search)", 4, [MANY, ONE, EMPTY, DISABLED], [
        "Tap the field: the list opens under it; tap an option and it is the value.",
        "Press Enter on the field, Down, Enter: the same by keyboard.",
        "With many options a search box shows: type to narrow the options.",
        "Press Esc: the list closes and the value is unchanged.",
        "Tap outside the open list: it closes.",
    ]),
    c!("pathfield", "Path field (browse the person's folders)", 4, [NORMAL, ERROR], [
        "Tap Browse: a list of the folders of the sample home opens.",
        "Tap a folder to go in, tap the up entry to come back.",
        "Choose a file: the field shows its path.",
        "Type a path that does not exist: the field says so and does not accept it.",
        "Press Esc in the open list: it closes and the old value stays.",
    ]),
    c!("multiline", "Multi-line text field", 5, [EMPTY, ONE, MANY, LONG], [
        "Tap the field and type two lines (Enter makes a new line): the field grows up to its largest height.",
        "Press the arrow keys, Home and End: the caret moves; Shift+arrows select.",
        "Select text with a finger drag or the mouse and press Ctrl+C: the selection is on the copy slot.",
        "Paste a long text (more than the field shows): it scrolls and keeps the caret in view.",
        "Press Backspace and Delete at both ends of the text: no crash, no lost text.",
        "Type until the limit: the field says it is full and keeps what it has.",
    ]),
    c!("richtext", "Rich text (links, selection)", 5, [NORMAL, LONG, ERROR], [
        "Tap a web link: the log says which address would open (nothing is opened here).",
        "Move the mouse over a link: it lights and its address shows.",
        "Find the link whose text shows one address and goes to another: it is marked as misleading.",
        "Drag over words (or long press a word): they are selected; Select all selects everything.",
        "Switch to Long text: lines wrap at the width and nothing runs over the edge.",
    ]),
    c!("toasts", "Toasts", 6, [NORMAL, ERROR], [
        "Tap Info, OK and Error: a toast of each kind appears in its colour.",
        "Tap four times quickly: no more than three are shown, the oldest goes.",
        "Wait: an info toast goes after about four seconds, an error after about eight.",
        "Tap a toast: it closes at once.",
    ]),
    c!("statusline", "Status line", 6, [NORMAL, LONG, ERROR], [
        "Tap Set OK, Set info and Set error: the line changes colour and words.",
        "Wait: the line clears by itself after a few seconds.",
        "Switch to Long text: the line is cut with an ellipsis, not over the edge.",
    ]),
    c!("tooltip", "Tooltip and hover", 6, [NORMAL], [
        "Rest the mouse on a button for half a second: a tip shows next to it.",
        "Move off the button: the tip goes at once.",
        "Touch only: long press a button, the tip shows for a few seconds (peek).",
        "Move over the rows: the row under the pointer lights, only one at a time.",
        "Put a button near the right edge: its tip stays inside the pane.",
    ]),
    c!("cards", "Cards: badges, chips, progress, stats, legend, empty state", 6, [NORMAL, EMPTY, LONG, ERROR, BUSY], [
        "Look at the badges: each tone (info, ok, warn, error) is readable.",
        "Tap the chips: the chosen chip is marked and the log says which.",
        "Look at the progress bars: the fill matches the number and is not drawn past the end.",
        "Look at the stat cards: they wrap to the width, numbers are not cut.",
        "Switch to Empty: the empty state shows its title, its sentence and its button.",
        "Switch to Long text: labels are cut, nothing runs over its card.",
    ]),
    c!("icons", "Icons", 6, [NORMAL], [
        "Look at the whole set: every icon is drawn, none is empty or cut.",
        "Switch the Look to Light and High contrast: every icon is still visible.",
        "Switch the text size to 3x: the icons scale with the row.",
        "Tap an icon: its name is in the event log.",
    ]),
    c!("table", "Table", 7, [MANY, ONE, EMPTY, LONG], [
        "Tap a column title: the rows sort by it; tap again: they sort the other way.",
        "Tap a row: it is chosen; the log says its id.",
        "Tap a row action (Open, Delete): the log says which action on which row.",
        "Make the pane narrow (the Pane switch): the less important columns drop away, the first stays.",
        "Scroll with the wheel and a finger drag: the header stays in place.",
        "Switch to Long text: cells are cut, rows keep their height.",
    ]),
    c!("filesview", "Files view (the sample home)", 8, [NORMAL, ERROR, EMPTY], [
        "Open a folder, then go up: the list follows and the path shows.",
        "Select a text file: its preview shows beside or below the list.",
        "Start a new folder: the name field takes the keys; Enter makes it after the question.",
        "Rename and delete a file: each asks a question first, and No changes nothing.",
        "Switch to Error: the view says what is wrong in words and offers a way back.",
    ]),
    c!("chatview", "Chat view (a scripted assistant)", 9, [NORMAL, ERROR], [
        "Type a question and press Enter: your line and the assistant's answer appear.",
        "Send a second line: the assistant asks to use a tool and shows the approval card.",
        "Tap Deny, then ask again and tap Approve: the card closes each time and the answer follows.",
        "Scroll the transcript with the wheel and a finger drag.",
        "Paste a long line: it wraps and the input grows up to its limit.",
    ]),
    c!("browserview", "Browser view (sample pages)", 9, [NORMAL, ERROR], [
        "Open the first page: its title and lines show.",
        "Tap a link: the next page loads; Back and Forward walk the history.",
        "Type an address in the bar and press Enter: a page that exists loads, one that does not says so.",
        "Search in the page: matches are counted.",
        "Tap Reload and Stop: the state of the bar follows.",
    ]),
    c!("terminalview", "Terminal view (a scripted shell)", 9, [NORMAL, ERROR], [
        "Type `help` and press Enter: the sample answers with its commands.",
        "Press Up: the last line comes back for editing.",
        "Type a line that changes something: a question card shows and No changes nothing.",
        "Scroll the output with the wheel.",
        "Paste several words: they arrive as one text event.",
    ]),
    c!("editorview", "Editor view (a sample file)", 9, [NORMAL, LONG, EMPTY], [
        "Tap in the text and type: the text changes and the file is marked as changed.",
        "Press Ctrl+Z and Ctrl+Y (or the undo buttons): changes go back and forth.",
        "Select with Shift+arrows and type: the selection is replaced.",
        "Scroll with the wheel and a finger drag; the line numbers stay in place.",
        "Press the save key or tap Save: the log shows the text that would be saved.",
    ]),
    c!("audioview", "Audio view (a sample player)", 9, [NORMAL, ERROR], [
        "Tap Play: the position counts up; Pause stops it.",
        "Tap the seek bar and use Left and Right: the position moves.",
        "Change the volume and Mute: the level shows.",
        "Tap the next and previous track.",
        "Switch to Error: the player says what is wrong and Play stays safe.",
    ]),
    c!("cameraview", "Camera view (sample cameras)", 9, [NORMAL, ERROR, EMPTY], [
        "The first sample camera shows a picture that changes.",
        "Tap a camera: it is enlarged; Back returns to the grid.",
        "Switch to Error: a camera that cannot be reached says so in its cell, the others keep going.",
        "Switch to Empty: no cameras, the view says so.",
        "Look for the indicator that a camera is live.",
    ]),
    c!("pointers", "Pointer monitor", 10, [NORMAL], [
        "Touch or click anywhere on the pad: down, move and up are logged with coordinates.",
        "Press with two fingers (touch only): two pointer ids are logged.",
        "Move the mouse over the pad without a button: hover moves are logged (mouse only).",
        "Turn the wheel over the pad: the wheel number is logged, positive is towards older content.",
        "Press on the pad, move out of it and let go: the up arrives, or a cancel.",
    ]),
    c!("keys", "Key monitor (keys and modifiers)", 10, [NORMAL], [
        "Press a letter: the key is logged as a character.",
        "Press Ctrl+C, Ctrl+Shift+C and Alt+X: each is logged with its modifiers.",
        "Press Home, End, PageUp, PageDown and F1 to F12: each is logged by name.",
        "Press Shift+Tab and Shift+Arrow: each is logged with shift.",
        "Press Esc: it is logged and does not leave the app while the pad has the keys.",
    ]),
    c!("textin", "Text input monitor", 10, [NORMAL, LONG], [
        "Type letters: each arrives as a key or as text; the monitor shows which.",
        "Paste a sentence: it arrives as one text event with its length.",
        "Compose an accented character (dead key or input method): the finished character arrives once.",
        "Open the on-screen keyboard (touch): it opens when the field is tapped and closes when it is left.",
        "Paste text with a line break: the break is kept or dropped as the field says.",
    ]),
];

/// The components of one group, in order.
pub fn of_group(g: usize) -> impl Iterator<Item = &'static Component> {
    COMPONENTS.iter().filter(move |c| c.group == g)
}

pub fn find(id: &str) -> Option<&'static Component> {
    COMPONENTS.iter().find(|c| c.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Works,
    Broken,
    Skip,
}

impl Mark {
    pub fn key(self) -> char {
        match self {
            Mark::Works => 'W',
            Mark::Broken => 'B',
            Mark::Skip => 'S',
        }
    }
    pub fn from_key(c: char) -> Option<Mark> {
        match c {
            'W' => Some(Mark::Works),
            'B' => Some(Mark::Broken),
            'S' => Some(Mark::Skip),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Mark::Works => "Works",
            Mark::Broken => "Broken",
            Mark::Skip => "Skip",
        }
    }
}

/// What the tester marked, by component and step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    map: BTreeMap<(String, usize), Mark>,
}

/// The counts of one component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub works: usize,
    pub broken: usize,
    pub skip: usize,
    pub steps: usize,
}

impl Counts {
    pub fn untested(&self) -> usize {
        self.steps.saturating_sub(self.works + self.broken + self.skip)
    }
}

impl Marks {
    pub fn get(&self, id: &str, step: usize) -> Option<Mark> {
        self.map.get(&(id.to_string(), step)).copied()
    }

    /// Mark a step; marking the same again takes the mark away.
    pub fn set(&mut self, id: &str, step: usize, m: Mark) {
        let k = (id.to_string(), step);
        if self.map.get(&k) == Some(&m) {
            self.map.remove(&k);
        } else {
            self.map.insert(k, m);
        }
    }

    pub fn counts(&self, c: &Component) -> Counts {
        let mut n = Counts { steps: c.steps.len(), ..Counts::default() };
        for i in 0..c.steps.len() {
            match self.get(c.id, i) {
                Some(Mark::Works) => n.works += 1,
                Some(Mark::Broken) => n.broken += 1,
                Some(Mark::Skip) => n.skip += 1,
                None => {}
            }
        }
        n
    }

    pub fn totals(&self) -> Counts {
        let mut t = Counts::default();
        for c in COMPONENTS {
            let n = self.counts(c);
            t.works += n.works;
            t.broken += n.broken;
            t.skip += n.skip;
            t.steps += n.steps;
        }
        t
    }

    /// The text kept: one line `component step W|B|S` per mark.
    pub fn to_text(&self) -> String {
        self.map.iter().map(|((id, i), m)| format!("{id} {i} {}\n", m.key())).collect()
    }

    /// Read what [`Marks::to_text`] wrote; lines that name no component or step of this catalogue are dropped.
    pub fn from_text(t: &str) -> Marks {
        let mut map = BTreeMap::new();
        for l in t.lines() {
            let mut w = l.split_whitespace();
            let (Some(id), Some(i), Some(m)) = (w.next(), w.next().and_then(|i| i.parse::<usize>().ok()), w.next().and_then(|m| m.chars().next()).and_then(Mark::from_key)) else { continue };
            if find(id).is_some_and(|c| i < c.steps.len()) {
                map.insert((id.to_string(), i), m);
            }
        }
        Marks { map }
    }

    /// The summary as Markdown: one row per component and the overall score.
    pub fn summary_markdown(&self) -> String {
        let t = self.totals();
        let mut o = String::from("# Widgets bench summary\n\n");
        o.push_str(&format!("Overall: {} of {} steps work ({}%), {} broken, {} skipped, {} not tried.\n\n", t.works, t.steps, score(&t), t.broken, t.skip, t.untested()));
        o.push_str("| Component | Works | Broken | Skip | Not tried |\n|---|---|---|---|---|\n");
        for c in COMPONENTS {
            let n = self.counts(c);
            o.push_str(&format!("| {} | {} | {} | {} | {} |\n", c.title, n.works, n.broken, n.skip, n.untested()));
        }
        o
    }
}

/// The score: the share of the steps that were not skipped and not left that work, rounded down; 0 when nothing was judged.
pub fn score(t: &Counts) -> usize {
    let judged = t.works + t.broken;
    (t.works * 100).checked_div(judged).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_component_has_three_to_eight_steps_and_its_own_id_and_a_known_group() {
        let mut ids = std::collections::BTreeSet::new();
        for c in COMPONENTS {
            assert!((3..=8).contains(&c.steps.len()), "{} has {} steps", c.id, c.steps.len());
            assert!(ids.insert(c.id), "{} twice", c.id);
            assert!(c.group < GROUPS.len() - 1, "{} is in a component group", c.id);
            assert!(!c.states.is_empty() && !c.title.is_empty());
            assert!(c.steps.iter().all(|s| s.len() > 20), "{}: a step is a concrete sentence", c.id);
        }
        assert!(ids.len() >= 30);
        for g in 0..GROUPS.len() - 1 {
            assert!(of_group(g).count() > 0, "group {} has components", GROUPS[g]);
        }
    }

    #[test]
    fn marking_twice_takes_the_mark_away_and_the_text_round_trips() {
        let mut m = Marks::default();
        m.set("listview", 0, Mark::Works);
        m.set("listview", 1, Mark::Broken);
        m.set("treeview", 2, Mark::Skip);
        assert_eq!(m.get("listview", 0), Some(Mark::Works));
        m.set("listview", 0, Mark::Works);
        assert_eq!(m.get("listview", 0), None);
        m.set("listview", 1, Mark::Skip);
        assert_eq!(m.get("listview", 1), Some(Mark::Skip), "another mark replaces it");
        let back = Marks::from_text(&m.to_text());
        assert_eq!(back, m);
    }

    #[test]
    fn the_reader_drops_what_the_catalogue_does_not_know_and_never_panics() {
        let m = Marks::from_text("listview 0 W\nnonsense 0 W\nlistview 99 W\nlistview x W\nlistview 1 Q\n\u{0}\u{1} garbage here\nlistview 2 B extra");
        assert_eq!(m.get("listview", 0), Some(Mark::Works));
        assert_eq!(m.get("listview", 2), Some(Mark::Broken));
        assert_eq!(m.totals().works + m.totals().broken, 2);
    }

    #[test]
    fn counts_and_the_overall_score_follow_the_marks() {
        let mut m = Marks::default();
        let lv = find("listview").unwrap();
        for i in 0..3 {
            m.set("listview", i, Mark::Works);
        }
        m.set("listview", 3, Mark::Broken);
        m.set("listview", 4, Mark::Skip);
        let n = m.counts(lv);
        assert_eq!((n.works, n.broken, n.skip, n.steps, n.untested()), (3, 1, 1, 6, 1));
        assert_eq!(score(&m.totals()), 75, "3 works of 4 judged");
        assert_eq!(score(&Counts::default()), 0);
        let md = m.summary_markdown();
        assert!(md.contains("Overall: 3 of ") && md.contains("| ListView (one choice) | 3 | 1 | 1 | 1 |"), "{md}");
    }
}

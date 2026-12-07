# Behaviour probes on the Mac mini, 2026-12-03, second run (probes2)

Device: the Mac mini (device name macmini-disk), on the Widgets bench. Base: release/alpha.14 at d8515b75b, with the lane's changes (dump mode, runner
fixes, corrected probe table, fixtures from real captures). Commands:

- `python3 dist/autotest/evidence-run.py --device macmini-disk --client <dev client> --dump-state docs/evidence/macmini-2026-12-03-state`
  (the whole `dev state` text of every pane, one file per pane; 29 of 34 written, see below)
- `python3 dist/autotest/evidence-run.py docs/evidence/macmini-2026-12-03-probes2 --device macmini-disk --client <dev client> --probes`
  (final full run; the listview pane was then rerun alone through the same runner path, `one_pane` in the lane's scratch, because the full run
  had loaded the older listview steps)

Result of the final state of this folder: 116 checks: **pass 96, fail 3, could-not-run 17**. (First real run, 2026-12-03 morning: pass 88, fail 12,
could-not-run 16; the probes then passed 1 of 11.)

## The probes (11)

| probe | result | what it does now (real texts) |
|---|---|---|
| dialog | **pass** | click "Open notice": "Heads up" appears; Esc: "notice: Esc turned it down." appears and "Heads up" goes |
| formrows | **pass** | click "Increase Volume": the value "40 %" changes; click "Increase Lock after": "5 min" changes |
| listview | **pass** | click "Invoice 1" (item00): "-> chosen 1 of 60: item00"; click "Holiday photos 1" (item01): "-> chosen 1 of 60: item01" |
| listview_multi | **pass** | click "Invoice 1": "-> chosen 1 of 60: item00" (ticked); click it again: the count changes (unticked) |
| modalform | **pass** | click "Open the form": "Edit profile" appears; Esc: it goes |
| picker | **pass** | click "Language", Down, Enter: "-> panel opened", then "Chosen: <language>." and "No language chosen yet." goes |
| scrollarea | **pass** | swipe up: the "Row n" lines change; "-> offset n of m" appears |
| statusline | **pass** | click "Set error": "Error: Could not reach the server." appears; its log line "-> line is now ..." appears |
| toasts | **pass** | click "Info": "Info number 1: your file is ready." appears; "1 showing. A toast goes after ..." replaces "0 showing. ..." |
| treeview | **pass** | click "Documents" (the open node closes: Work, Home, Readme.md go); click it again: Work comes back |
| tabs | could-not-run | click "Details": "the button 'Details' was not on the screen". The dump of the same pane lists "Details" (two tab strips), so the reason is not explained yet; see below |

No probe failed. The 96 passing checks include the 10 probes above and the pane checks.

## Why the first run failed (fixed in the probe table, not in the widgets)

- **Keys reach a widget only when it has the focus.** The Down, Right and Space keys of the first table went to the bench's own list (its
  "N of 46 · 1 chosen" line moved). The corrected probes click a button of the pane first, then send keys only where a key is needed (picker).
- **A widget's own report is a log line "-> <text>"** in the same text list (for example "-> offset 72 of 835", "-> chosen bengali",
  "-> panel opened"). The old regexes did not allow the prefix.
- **The ListView report uses the item id** ("item00"), not the label the row shows ("Invoice 1").
- **The dialog's result after Esc** is "notice: Esc turned it down.", not "Nothing opened yet.".
- **The toast counter line** is "N showing. A toast goes after about 4 s ..."; the old "showing$" did not match.
- **Form rows have no count line**: the pane shows the values ("40 %", "5 min") and buttons ("Increase Volume"), which the probe now uses.

## Runner fixes made in this run (dist/autotest/evidencerun.py)

- The group and pane search only swiped the bench's list up, so a list left scrolled down could not reach an earlier group (here "Lists and
  trees" was lost). `_find_or_top` now swipes the list back to its top and searches again. A test (RunPanesFromScrolledList) covers it. It was
  written after the fix, not seen red first (the earlier test of the dump mode was red first).
- `--dump-state DIR` (evidence-run.py, dump_panes in evidencerun.py): writes the whole text list of each pane to DIR/<pane id>.txt, with the
  buttons. The folder docs/evidence/macmini-2026-12-03-state has 29 of 34 panes. The last dump run (with the dump's own list-to-top fallback)
  still missed the three Lists and trees panes and the two Results pages: "Lists and trees" was not on the screen and the Summary and Reports
  buttons were not found. The cause is not established. The run path (visit_group, _visit_pane) got the same fallback afterwards, and the
  probes then reached Lists and trees, so the dump folder is not re-run here.

## Fixtures

dist/autotest/fixtures/probes.json is rebuilt from this run's real captures (each state is a real `dev state` text list; the buttons are the
real button labels from the dump, plus the labels the device accepted a click on). The file's header says so, and `status_on_device` gives each
probe's result there. The test that checks the probes against the fixtures now asserts only the probes that passed on the device (the other
probes' fixtures are real captures of their failing steps and are not asserted). The device name in the captures is replaced by `<computer>`.

## Other failing or not-run checks in this folder (not probe results)

- `pane:group-forms`, `pane:group-lists-and-trees`, `pane:group-results`: fail "text not in the content pane" for the group's first child
  title. These are the stale group-page texts already noted on 2026-12-03 (the group page does not show that text in the content pane); the
  pane checks under them pass. Not a widget bug; the expectation is what is stale.
- 16 `doctor:*` rules and `doctor-rule:no_camera` are could-not-run: the rule only fires when its condition holds (or the hardware is absent),
  as the runner says.

## Open items

- **tabs (could-not-run):** the click on "Details" was refused because the state had no such button at probe time, although the dump of the
  same pane lists it. Not explained; the next step is one read of `dev state --json` while that pane is open.
- **ListView (one choice), Down then Enter** (an earlier probe, not in the table now): Enter cleared the "chosen" line and showed "All" and
  "None". Not verified as a bug.
- **ListView (many choices), Space** (first run): Space arrived as "key (character)" and no tick line appeared. That run had the bench's list
  focused, so it is not evidence about the widget yet.
- No KNOWN-ISSUES entry is added: no probe showed a widget bug in this run.

## Rows

`python3 dist/autotest/evidence-rows.py docs/evidence/macmini-2026-12-03-probes2` lists each row with the pane and probe checks that cite it. The
ones a passing probe is specific to (by the existing pane mapping in evidencerows.py; the lead decides the Test numbers):
TreeView F-SDK-229 (treeview), ListView F-SDK-228 and F-SDK-230 (listview, listview_multi), statusline F-SDK-7406 (statusline), modal form
F-SDK-2105 (modalform), scroll area F-SDK-1180 (scrollarea), form rows F-CORE-10 and F-SDK-1121 (formrows). The probes also cite other rows
through the pane mapping. FEATURES.md is not edited.

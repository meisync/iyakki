# Feature Board Markdown (FBM), version 0.1 (draft)

A plain-Markdown format for the list of features of a software project: what each feature is, how far it is built,
how well it is proven, what it waits for, and which tests and files belong to it. One file, readable on any forge,
editable by hand, parseable by a small program, and the same file drives a board view, a scheduler for people or
agents, and a release gate.

Status: draft for discussion. IYAKKI's own `FEATURES.md` is the first dialect (section 12). The specification text
may be copied and implemented freely (licence of this document: CC0 1.0).

Key words MUST, SHOULD and MAY are used as in RFC 2119.

---

## 1. Goals and non-goals

Goals

1. **Human first.** A person reads and edits the file in any text editor. No generated noise, no tool is needed to write it.
2. **Machine safe.** A parser can read it without guessing: one grammar, closed vocabularies, explicit versions.
3. **Honest progress.** "Built" and "proven" are two numbers, and the proof scale says what kind of evidence counts.
4. **Dependencies as data.** What a feature waits for is a column, not a sentence, so a board can show *ready*, *waiting*
   and *blocked* and compute the critical path.
5. **Diff friendly.** One feature per line, stable ids, so a pull request shows exactly which features moved.
6. **Extensible without forks.** New columns and values have a defined place.

Non-goals: replacing an issue tracker (issues are bugs and conversations, features are the promised behaviour),
assigning people, time tracking, or storing test output (the file links to tests, it does not hold results).

## 2. File

* Name: `FEATURES.md` by default. A project MAY use another name and declares it in its tooling config. Encoding UTF-8, line
  ending LF (a reader MUST accept CRLF).
* A file has an optional **header block**, then any number of **sections**, each with one or more **tables**. Text outside
  tables is ignored by tools and is for people.
* Tables use GitHub-flavoured Markdown pipe syntax. A cell MUST NOT contain a line break or an unescaped `|`.
  Write `\|` inside a cell; a reader MUST unescape it.

### 2.1 Header block (recommended)

An HTML comment on the first lines, so it is invisible when rendered:

```
<!-- fbm: 0.1
     scale: evidence-5
     id-pattern: ^F-[A-Z0-9]+-[0-9]+$
     statuses: planned, partial, done, blocked, parked, deprecated
-->
```

* `fbm` the format version. A reader that does not know the version MUST say so and stop, not guess.
* `scale` the proof scale of section 5 (default `evidence-5`).
* `id-pattern` the project's id grammar (default shown). Ids are matched with this expression.
* `statuses` the status vocabulary in use (default shown); extra statuses MUST be prefixed `x-`.

Unknown keys MUST be ignored. A file without a header is read with the defaults of the version the reader implements.

### 2.2 Sections

A Markdown heading (`##`, `###`) names a **group** of features (an area, a milestone, a release). The group of a row is
the nearest heading above its table. Groups have no meaning to the format beyond display and filtering.

## 3. The table

The first row of each table is the header. Column names are case-insensitive; order is free. A reader finds columns by name,
never by position. A table is a **feature table** if it has at least the columns `ID` and `Feature`.

### 3.1 Core columns

| Column | Required | Content |
|---|---|---|
| `ID` | yes | Unique id (section 4). |
| `Feature` | yes | One sentence of the promised behaviour, in plain words. What a user can do, not how it is coded. |
| `Status` | yes | One word of the vocabulary (section 6). |
| `Impl` | yes | Integer 0 to 100: how much of the behaviour is written. |
| `Test` | yes | A level of the proof scale (section 5). |
| `Depends` | no | Ids this feature waits for (section 7). |
| `Tests` | no | The tests that prove it (section 8). |
| `Files` | no | Source paths or globs that carry it. |
| `Acceptance` | no | The checks that make it done (section 9). |
| `Notes` | no | Free text: what was run and where, what was not, links. |

`Impl` and `Test` MAY be merged in one column `Impl/Test` written `90/50` (the IYAKKI dialect). A reader MUST accept both
forms and treat them identically.

### 3.2 Optional columns

`Priority` (`P0` to `P3`, P0 first), `Phase` (free token such as `M1`, `P4`), `Owner` (a handle, never a real name
if the project is public), `Manual` (section 10), `Severity`, `Repro`, `Logs` (for rows that describe a defect), `Since`
(ISO date). Any other column MUST be named `x-...`; a reader MUST keep and re-write columns it does not know.

## 4. Ids

* Grammar: area, number. Default `F-AREA-nn`: `F` a fixed letter, `AREA` capital letters and digits, `nn` digits. The number has
  no meaning (no ordering by time is implied).
* Ids are **unique in the file and never reused**, even after a feature is deprecated. A deleted row's id stays reserved.
* An id is the stable handle for links from code comments, commits (`Refs F-AREA-12`), tests and other features.

## 5. The proof scale

`Impl` answers "is the code written". `Test` answers "what kind of evidence says it works". The default scale `evidence-5`:

| Test | Meaning |
|---|---|
| 0 | Nothing was run. |
| 30 | Parts were run, or only with stand-ins. |
| 50 | Automated tests pass with fakes or stubs. **The ceiling for anything that did not touch the real thing.** |
| 70 | Run against the real thing in part (real service, real device, real data), or all against the real thing on one platform. |
| 100 | A complete real run of the whole behaviour, by someone, recorded in `Notes` with where and when. |

Rules: a writer MUST NOT raise `Test` above the highest level that was actually run. Allowed values are exactly 0, 30, 50, 70
and 100. A project MAY define its own scale in the header (`scale: custom`) and then lists the allowed values and their
meaning in a table named `Scale`; a tool MUST then read the allowed values from there.

## 6. Status vocabulary

| Status | Meaning | Constraint |
|---|---|---|
| `planned` | Accepted, nothing built. | `Impl` = 0 and `Test` = 0. |
| `partial` | Between planned and done. | Not (`Impl` = 100 and `Test` = 100). |
| `done` | Built and proven. | `Impl` = 100, `Test` = 100, and `Manual` is `none` or `passed`. |
| `blocked` | Cannot proceed; `Notes` or `Depends` says on what. | Any numbers. |
| `parked` | Deliberately set aside. Left out of percentages. | Any numbers. A parked row is not deleted and not deprecated. |
| `deprecated` | Superseded or dropped. Left out of percentages. | Keeps its id for ever. |

## 7. Dependencies

`Depends` is a comma-separated list of ids: `F-APP-01, F-DB-02`. Whitespace around ids is ignored. Free words are
allowed in `Notes` but are **not** dependencies.

Optional typed form, for readers that support it: `needs:F-A-1, after:F-B-2, related:F-C-3`.

| Kind | Meaning |
|---|---|
| `needs` (default for a bare id) | Hard dependency: the feature cannot be finished or proven before it. |
| `after` | Order only: finish this one later, but it does not use it. |
| `related` | Link for navigation. No effect on state. |

Validation (a conforming validator MUST check all of these and report each with the line number):

1. every id in `Depends` exists in the file (or in an imported file, section 11);
2. no feature depends on itself;
3. the `needs` and `after` edges contain no cycle; the error prints the cycle path (`F-A-1 -> F-B-2 -> F-A-1`);
4. a `done` feature does not `need` a feature that is `planned`.

Derived state of a feature (computed, never written in the file):

| Derived | Rule |
|---|---|
| `finished` | Status is `done`, `deprecated`. |
| `ready` | Not finished, not `blocked`, not `parked`, and every `needs` target is finished. |
| `waiting` | Not finished and at least one `needs` target is open and not blocked (lists them). |
| `blocked` | Status is `blocked`, or a `needs` target is blocked, or the feature sits on a cycle. |

The **critical path** is the longest chain of unfinished features along `needs` edges; a board SHOULD show it. A scheduler
that hands features to people or agents MUST take only `ready` features.

## 8. Tests

`Tests` lists test identifiers joined with `<br>`. An identifier is any of:

* a language path: `crate::module::test_name` (Rust), `pkg.module.TestClass.test_name` (Python, Java),
  `path/to/file.test.ts > describe > it` (JS);
* a file and a name: `tests/foo_test.go#TestThing`;
* a glob for a group: `tests/payment/*`.

Rules: every listed test SHOULD exist; a validator MAY check this with a project-supplied resolver. Matching a result to a
test: exact name first, then a name that ends the other at a path boundary. The file never stores results; a tool reads
them from the test runner's output (cargo, pytest, go test, jest, JUnit XML) and shows pass, fail or not run next to the
feature.

## 9. Acceptance

`Acceptance` lists short, checkable statements joined with `<br>`: `a dropped 200 KB file lands whole`,
`a second drop of the same name asks first`. A feature is `done` only when each acceptance line is covered by a listed test or
by a manual check noted in `Notes`. Lines are written so a person can answer yes or no.

## 10. Manual checks

`Manual` states whether a person has to look: `none`, `needed`, `passed <date> <where>`, `failed <issue id>`.
`done` with `needed` is invalid.

## 11. Several files and imports

A project MAY split the board: a line `<!-- fbm-import: docs/features/payments.md -->` includes another file's features
for id lookup and dependency checking. Ids stay unique across all imported files. Imports are relative paths inside the
repository; a reader MUST refuse paths that leave it.

## 12. The IYAKKI dialect (today's `FEATURES.md`)

Nine fixed columns `ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes`. It is valid FBM 0.1 except:

* there is no `Depends` column yet; links are written as words in `Notes` (`depends on`, `waits for`, `needs`, `after`,
  `blocked by` followed by ids) and read by the board as `needs`;
* `Pri` is the short name of `Priority`.

Migration: add a `Depends` column, move the links out of `Notes` into it, and the board and the scheduler read the column.
The words in `Notes` stay readable for people. A tool that finds both prefers the column.

## 13. Working copy: load, use, write back

The file is the **source of truth**; everything else is a working copy that a tool may build and throw away.

**Load.** A tool reads the file once into a working copy: an in-memory model (rows by id, the dependency graph, the derived
states) or a linked database (for example one table `features` and one `edges`, filled from the file and rebuilt at any
time). The planner, the board, an optimizer that orders work, and agents read from the working copy; they never parse
the file again in a loop. The working copy keeps, per row, the **line number and the exact original text** of the line, and
the **content hash of the whole file** it was read from.

**Use.** Changes (status, `Impl`, `Test`, a `Depends` edit, a new `Notes` sentence) are made on the working copy. Reads
see the changes at once; nothing is written yet. A change records the row id, the column, the old value and the new
value (a change list). Validation (section 7) runs on the working copy before any write.

**Write back, once the work is complete.**

1. Re-read the file's hash. If it changed since the load, **merge by row**: take each changed row from the working copy
   only if the file's version of that row is still the old text; if both changed the same row, stop and report both
   versions (never overwrite silently).
2. Write only the lines of changed rows. Untouched lines stay byte for byte; row order and column widths stay as they are.
3. Replace the file **atomically** (write a temporary file in the same folder, flush, rename over the original).
4. Re-run validation on the written file; if it fails, restore the previous text and report.
5. The change list becomes the commit message body (`F-PAY-01 Status partial -> done`).

**Rules.** A working copy MUST NOT be the only place a result lives: an unsaved working copy is lost work, so a tool
writes back at the end of each unit of work (a feature finished, a lane ended), not only at exit. Several tools may hold
working copies of one file; the row-level merge above is what keeps them apart. A database is an index, not a second
record: deleting it loses nothing.

## 14. Conformance

A **reader** parses section 2 to 3, ignores unknown keys and columns, keeps what it does not know when writing back.
A **validator** also checks sections 4 to 7 and 10 and exits non-zero with `file:line: message` per problem.
A **board** also computes the derived states and the critical path. A **writer** changes one cell at a time and never
re-orders rows or re-formats untouched lines (so a diff shows only the feature that changed).

A conformance suite is a folder of small `.md` files with the expected result next to each (`.ok`, or `.err` with the
exact messages). A tool states the version of the suite it passes.

## 15. Worked example

```markdown
<!-- fbm: 0.1 -->

## Payments

| ID | Feature | Status | Impl | Test | Depends | Tests | Acceptance | Manual | Notes |
|---|---|---|---|---|---|---|---|---|---|
| F-PAY-01 | A customer pays an invoice by card and gets a receipt | partial | 80 | 50 | | `pay::card::charge_ok`<br>`pay::card::declined` | a declined card shows the reason<br>a receipt is mailed once | needed | Stub gateway only; real gateway run still to do. |
| F-PAY-02 | A refund returns money to the same card | planned | 0 | 0 | F-PAY-01 | | a refund over the paid amount is refused | none | |
| F-PAY-03 | Monthly report of paid and refunded totals | planned | 0 | 0 | F-PAY-01, after:F-PAY-02 | | totals match the ledger to the cent | none | |
```

Derived: F-PAY-01 is `ready` (nothing to wait for, not finished); F-PAY-02 and F-PAY-03 are `waiting` on F-PAY-01; the critical
path is F-PAY-01 to F-PAY-02 to F-PAY-03.

## 16. Open questions for the community

1. A `Parent` column for epics, or is a section heading enough?
2. Should `Test` levels be fixed (five values) or only ordered? IYAKKI keeps five because "fakes cap at 50" has proved useful.
3. A machine-readable sidecar (`FEATURES.json`) generated from the table, for tools that dislike Markdown?
4. Date and owner of the last change, from `git blame` or a column?
5. A registry of area prefixes for projects that share a board?
6. Should the row-level merge of section 13 also offer a three-way text merge inside the `Notes` cell?

## 17. Change log

* 0.1 (draft, 2026-12-19): first text, from IYAKKI's `FEATURES.md` practice and its board (`Depends`, `Files`,
  `Acceptance`, test results mapping).

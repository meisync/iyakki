# Testing

An SDK app is tested without a screen, a device or a network. The test loop for one app is seconds.

## The pieces

| Piece | What it is for | Where |
|---|---|---|
| `Host` | the same driver the shell uses; send events, record a frame | `iyakki_ui_sdk::host::Host` |
| `host.record()` | the frame as a `DisplayList`; read `texts()`, `a11y()`, `ops` | `list.rs` |
| `host.mouse(x, y, Phase::Down/Up, t_ms)` | a real tap through the gesture recogniser and the hit regions | `host.rs` |
| `host.touch = true`, `host.text_scale = 3.0` | the touch size rule and the largest text | `host.rs` |
| fake ports | `MemStorage`, `MemFiles`, `MemTerminal`, `MemMedia`, `MemBrowser`, `SharedAssistant` + `Turn::say/call` | the SDK modules |
| golden files | the first frame at three sizes, compared on every run | `tests/golden.rs` of a generated app |
| step files | a JSON list of steps (tap, key, expect-text, screenshot, golden) run through the `Host`, no Rust per check | `iyakki_ui_sdk::testkit`, `tests/steps/*.json` of a generated app |
| lints | `lint::style_literals`, the source scan, the manifest guard | in the generated tests |
| FakeCore | the core's own fakes for every facet (`FakeCore::file_tree_fake()`, `terminal_fake()`, `assistant_fake()`, `media_fake()`) for tests of the shell adapters | `crates/iyakki-core-fake` |

## The checks every app keeps

Copy them from the generated `tests/golden.rs`, they are the checklist in code: render at 360x740, 800x480 and 1280x720 and at text 1x and 3x; every control named, inside the pane, at least 44 high on touch; a tap, a key and a `Text` event do what they should; the storage port is used and its refusal is shown; the source has no styling numbers, no colour literals and no machine access; the manifest names no other IYAKKI crate.

## A test, step by step

```rust
let mut h = Host::new(MyApp::new(), Look::default(), Arrangement::single(360, 740),
                      Box::new(MemDock::knowing(&["my-app"])), Box::new(MemWallpaper::default()));
let list = h.record();                                   // draw one frame
let (x, y) = centre(&list, "More");                      // find a control by its name
h.mouse(x, y, Phase::Down, 0); h.mouse(x, y, Phase::Up, 60);   // tap it
assert!(h.record().texts().contains(&"Pressed 1 times"));
```

The helper `centre` is in the generated test and in `crates/iyakki-ui-sdk/tests/docs_recipes.rs`.

## Embedded components in a test

Give the app the fake port and drive it with ticks: files (`MemFiles::put`), terminal (`MemTerminal`), audio (`MemMedia::put_file`, `advance`), chat (`SharedAssistant::new(vec![Turn::call("text", "tool", "{json}"), Turn::say("Done.")])`). Assert the order the person would see: the tool waits, the card is on screen, Allow runs it. `docs_recipes.rs` has one of each.

## Real-adapter tests

The shell-side adapter that turns an SDK port into the core's call is tested against the core's fakes, not the SDK's memory ports: `FakeCore` in `iyakki-core-fake`. These tests live next to the adapter in `crates/iyakki-apps`. An app author writes one only when adding a component or an adapter.

## The contract tests (run before you hand work over)

`cargo test -p iyakki-core --test boundary --test dependency_ratchet --test ui_agent_uses --test feature_matrix --test kernel_single_reader`. They guard the layer rules (no `iyakki_agent::` in the UI, ratchets only shrink), the feature matrix and the single kernel reader. A new app crate that depends on anything but the SDK trips them.

## app-check: the fast author check

`./run.sh app-check PATH` (or `python3 dist/sdk/app-check.py PATH`) runs only what an app author can hit and prints a short numbered list: `N. file:line [rule] what is wrong`, then `Fix:`, and `Before:` and `After:` where a snippet helps. Two parts: the static checks of the source and the manifests (other IYAKKI dependencies, machine access, colour literals, styling numbers, unnamed controls, a changing tool that does not ask, `app.toml`), which take milliseconds and need no build; then the app's own `cargo test`, whose failures are turned into the same list. `--no-tests` runs the static part only; `--contract` also runs `boundary`, `dependency_ratchet` and `ui_agent_uses` (inside the repository); `--cargo "CMD"` runs cargo through a wrapper (a remote build host). Exit code 0 means no problems. `python3 dist/sdk/app-check.py --selftest` checks the checker against samples and the recipes.

## The loop (build and test only what changed)

See `docs/development/FAST-LOOP.md`. For one app: `cargo test -p iyakki-app-NAME` is a few seconds when the cache is warm; `dist/scripts/test-affected.py --quick --run` runs only the crates you changed. The SDK's own tests: `cargo test -p iyakki-ui-sdk`.

## Step files

A check without Rust: a JSON step file drives the app through the same `Host` and prints a short numbered PASS/FAIL list (`iyakki_ui_sdk::testkit`). An app made with `iyakki new-app` has `tests/steps.rs`, which runs every `tests/steps/*.json`; add a file, run `cargo test`. The example below is run by `crates/iyakki-ui-sdk/tests/testkit.rs` against the list recipe (rows Alpha, Beta, Gamma), so it cannot go stale.

```json
{
  "name": "list: pick a row, walk with the keys, resize",
  "steps": [
    {"expect-control": "Alpha"},
    {"tap": "Beta"},
    {"expect-text": "Beta"},
    {"key": "down"},
    {"resize": [800, 480]},
    {"text-scale": 2},
    {"wait": 100},
    {"expect-no-text": "Delta"},
    {"screenshot": "out/wide.png"},
    {"dump-tree": "out/wide.json"},
    {"golden": "list-wide"}
  ]
}
```

| Step | Argument | What it does |
|---|---|---|
| `tap` | control name | a real tap (down, up) on the centre of the named control |
| `type` | text | text for the focused field |
| `key` | `enter`, `esc`, `tab`, `up`, `down`, `f5`, `a`, `ctrl+c` | one key |
| `wait` | milliseconds | moves the clock on with heartbeats |
| `resize` | `[w, h]` | the pane size |
| `text-scale` | 0.5 to 4 | the person's text size |
| `touch` | true or false | the touch size rule |
| `expect-text` / `expect-no-text` | text | some drawn text contains it / none does |
| `expect-control` | control name | a named control is on the screen |
| `expect-region` | `[name, x, y, w, h]` | the named control lies inside that rectangle (headless run only) |
| `screenshot` | `file.png` | the frame drawn by the reference renderer |
| `dump-tree` | `file.json` | size, focus, drawn texts, every named control with role and rectangle |
| `golden` | name | compare that dump with `golden/NAME.json`; a missing one is written; `IYAKKI_GOLDEN_WRITE=1` updates a changed one |

A run prints `N. PASS step` or `N. FAIL step` with a `why:` line (the controls that are on the screen when one is missing), then `PASS: n steps` or `FAIL: k of n steps failed`; every step runs even after a failure, and a test fails when any did. In a test: `assert_steps(&mut host, json, &mut out)` or `run_steps`, which returns the `Report`; `MemOut` keeps the files in memory, and a folder writer is a few lines that implement `StepOut` in the test itself (the SDK has no disk access; the sample app's `tests/steps.rs` and the template of `iyakki new-app` carry one). `iyakki sdk test APP SCRIPT.json` runs one step file against an app crate made by `iyakki new-app`: it checks the folder and the file, then runs `cargo test --test steps` there with `IYAKKI_STEP_FILE` naming the file, so the app's own step runner plays just that script (a failed step is a failed run and a non-zero exit; it needs `cargo`). The same file against a paired device: `iyakki dev steps FILE.json [-o DIR]` (scopes debug and input) runs `tap`, `tap-nth LABEL#N`, `type`, `clear`, `key`, `focus-next`, `focus-prev`, `scroll`, `wait`, `expect-text`, `expect-no-text`, `expect-control`, `expect-switch NAME=on|off`, `expect-focus LABEL`, `screenshot` and `dump-tree` through the device's own state, click, input and screenshot calls (`type` and `clear` go only into a focused plain text field of an app: they are refused on Home, over an approval or power card and in any secret, password, vault, key or token field, where the text is never printed; `key` on Home sends movement keys only; `iyakki dev steps --words` lists the words of the client; the device hides text in secret fields, chat, terminal, browser and editors, so `expect-text` there fails and says so); `resize`, `text-scale`, `touch`, `golden` and `expect-region` belong to the headless run and fail by name on a device. The run against the QEMU emulator waits for `iyakki sdk emulator` (F-SDK-9999n, not built).

## Docs are tests too

`cargo test -p iyakki-ui-sdk --test docs_recipes --test docs_fresh` compiles every recipe and fails when a reference page or a code block in these guides is stale.

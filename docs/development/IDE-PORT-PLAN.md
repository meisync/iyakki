# IDE port: the uses that are left and the order of the slices

**For:** whoever continues the Ide move (APP-DEVELOPMENT-PROCEDURE.md section 10). **State:** `IdePort` (`ide_port.rs`) already answers the person, policy, role, data folder, audit, core, settings, clock and the facets the panes read (CHAT-IDE-PORTS-PLAN.md). This plan covers the uses the inventory still counts in the non-test IDE files: `.services`, the word `Services`, `cx.host`, `cx.chat` (31 at the start of this lane).

Rule: a new need becomes a method of `IdePort` (real answers from `AppCx`, fake from memory), never a new `cx.` in an IDE file. Each method returns a facet, a closure or plain data; the `AppCx` side is a one-line wrapper in `apps/mod.rs`, so `ide_port.rs` itself names no `Services`.

## Groups

| Group | Uses (file) | Port methods | Slice |
|---|---|---|---|
| dev deploy | `ide_tile.rs` `dev_deploy()` twice (targets, deploy) | `dev_deploy()` | 1 (done) |
| router | `ide_ui.rs` `router_plan_rows` | `router_plan_rows()` | 1 (done) |
| git keys, platform | `ide_git.rs` `git_keys`, `platform_real` | `git_keys(session)`, `platform_services()` | 1 (done) |
| fleet | `ide.rs` `fleet_attach_workspace`, `fleet_member_chips`, `fleet_context_conflicts`, `fleet_context_settle` (4 uses) | `fleet_attach_workspace(..)`, `fleet_members_src()`, `fleet_conflicts_src()`, `fleet_settle_src()` | 2 |
| task runner and hooks | `ide_tasks_run.rs` `cx.services` x2, `cx.host`, `cx.chat` (`user_tools`, `inbox`, the chat backend, the host, MCP servers) | `task_tools(..)` (a maker bound to the person), `inbox()`, `chat_backend()` | 3 |
| the word "Services" | `ide_k8s.rs` (`Kind::Services`, `Want::Services`, `snap.services`), `ide.rs` (`Want::Services`), `ide_ui.rs` (`Glyph::Services`) | none: names, not uses of the shell context; the inventory pattern counts them | 4 (rename only where the type is the IDE's own) |

What is not a use and stays: `w.chat` and `self.chat` in the IDE files are the IDE's own chat pane (`ChatApp`), not the shell's `cx.chat`.

## Order

1. Dev deploy, router rows, Git keys, platform services (4 uses) with fake-port tests in `ide_fake_tests.rs`.
2. Fleet (4 uses).
3. Task runner and hooks (4 uses).
4. The word "Services" (about 20 matches that are enum variants and a snapshot field): rename the IDE's own variants, or leave and say so; `Glyph::Services` belongs to the UI kit and cannot be renamed here.

After the slices the row still says "to do" until the non-test uses are 0; `AppCx` mentions (about 144) are the entry points and the callees that take `&AppCx`, the work of CHAT-IDE-PORTS-PLAN.md step 1.

## State at the end of the Ide move (alpha.11)

The fleet and task-runner slices were already on the port; the last handle in the non-test IDE code was `snap.services` in `ide_k8s.rs` (the Kubernetes snapshot's own Service list, a field of `iyakki-k8s-model`), now taken by pattern. All 16 non-test IDE files are in `migrated_tiles.list` with their `AppCx` mentions (`ide.rs` 50, `ide_git.rs` 27, `ide_browser.rs` 25, `ide_tile.rs` 15, `ide_tasks_run.rs` 13, `ide_gitview.rs` 6, `ide_ui.rs` 5, `ide_preview.rs` 3, the rest 0); the numbers may only go down. The inventory still counts 7 "uses" that are the word Services as a tab label, enum variant or `Glyph::Services`, which the ratchet allows. What is left is CHAT-IDE-PORTS-PLAN.md step 1: turn the `&AppCx` callee signatures into `&dyn IdePort` so the counts fall.

## State after the signature slice (alpha.11)

`ide_port_more.rs` holds `IdePortMore: IdePort` (facets: the agent's functions, the deploy facet, the store, the editor's port, the external-agent executor maker; forwarders: the tile opener, the chat pane's resume/ask/local exchange/link menu/render, the docked preview's render and events) with its fake `FakeIdeMore`. The shell context implements both traits itself, so an entry point passes `cx` unchanged to a function that takes `&dyn IdePortMore`. Moved to the port: 30 functions of `ide.rs`, all of `ide_tasks_run.rs` and `ide_preview.rs`, 11 of `ide_tile.rs`, `draw_bottom` and `draw_chat` of `ide_ui.rs`. `AppCx` mentions now: `ide.rs` 20 (from 50), `ide_tile.rs` 2 (15), `ide_tasks_run.rs` 0 (13), `ide_ui.rs` 3 (5), `ide_preview.rs` 0 (3). What is left is the App trait's entry points and the functions that call into `ide_git.rs`, `ide_gitview.rs` and `ide_browser.rs` (`on_tick`, `modal_event`, `focused_key`, `own_event`, `submit_form`, `platform_event`, `handle_k8s_want`, `card_action`, `draw_main`, `render_ide`) until those files take a port; `scoped_cx` stays because the entry points hand it to the embedded views.

# App tools and skills: declared once, read everywhere

Owner, 2026-12-16: "this should be made generic, so new apps can expose tools and skills." Rows F-ASSIST-58 (built, partial) and F-ASSIST-59 to 62 (planned). Code: crate `iyakki-toolreg`.

## What was decided before (and what was not)

Found in the docs: tools of SDK apps are declared in code (`UiApp::tool_specs`, D-APPTOOLS-01, ALPHA-8-DECISIONS.md and UI-BOUNDARY.md section 13) and reach the model as `app__tool` while the app is open; an app's Settings page gets a chat tool (CHAT-REACHABILITY.md, F-CHAT-100 ratchet); `app.json` carries `requires` and capabilities (F-CORE-15) and a bundle has member kinds skill, tool, mcp, tile (F-CORE-26, BROWSER-EXTENSIONS-PLAN.md); skills are Markdown files with `name`, `description`, `triggers`, picked per request (F-ASSIST-03, `skills.rs`); `iyakki-app-author`, `iyakki-skill-author` and `CLAUDE-CODE-APP-DEVELOPMENT.md` teach an author to write a skill (body at most 3950 ASCII characters, at most 12 triggers). UTCP-PLAN.md only covers outside tool servers.

Nothing in the docs says an app declares its own skill, search words, always-loaded tools or approval class, and nothing says one place feeds the bridge, tool search and the tools page. The toolfind lane (KI-30300) hard-coded two names and three hint texts in `extagent/bridge.rs`. This design replaces that.

## The declaration

An app declares, once:

* `tools`: for each tool `name`, `purpose` (one line, "Use when the person asks to ..."), `words` (what a person says, at most 12), `group` (a tool group label, empty = the loop's own rule), `approval` (`free`, `asks`, `never-auto`), `schema` (JSON Schema of the arguments), `always_load` (bool), `requires` (capabilities such as `files:write`).
* `skills`: for each skill `id`, `title`, `file` (Markdown, the how-to: when to use which tool, in which order, with examples), `triggers`, `tools` it uses, `when_open` (offered whenever the app is open, default true).

Where it is written:

* Packaged apps: a section `assistant` in `app.json` (`{"assistant": {"tools": [...], "skills": [...]}}`; skill files are inside the package). `from_manifest` reads it; unknown keys are ignored; a manifest cannot say a tool is a core tool.
* Built-in SDK apps: `UiApp::declaration()` (default none), built with `declare::tools_from_specs(tool_specs(), extra)`. The specs already hold name, description, schema and `ask`; the declaration is made from them, so a tool added to `tool_specs` is declared at once and only the tools that answer a plain wish need an entry (purpose, words, always). The approval is always the spec's `ask`.
* Core chat tools of an app (`tales_story_add`, `app_open`): declared next to the tool in `iyakki-chatrun` with `core()`, which keeps the plain name. Only built-in code may do this.

## The registry (`iyakki-toolreg`)

One registry per process (`iyakki_toolreg::global()`). Built-in apps register at start-up (`iyakki-chatrun::apps::toolreg_builtin`, called from `iyakki-compose`); an installed signed package registers from its manifest when installed and is removed with the app.

Checks, all reasons at once, nothing kept on a refusal: app id letters, digits, `_`, `-`, at most 32, no `__`, not `mcp`, `utcp`, `core`, `approve`, `shell`, `iyakki`; tool names unique, `app__tool` at most 64 characters (so a package tool never clashes with a core tool, whose names have no `__`); a package cannot use `core`, nor take over a built-in app's id; purpose required, one line, at most 160 characters; at most 12 words of 32 characters; schema a JSON object; at most 40 tools and 4 skills; a skill text is ASCII, at most 3950 bytes, and names only tools the same app declares. The always-loaded budget: at most 2 per app, 12 in all, and at most 4 in all from installed packages, so a package cannot fill the list the built-in apps need.

Per-person visibility: the registry answers for a set of visible apps (`tools(visible)`, `skills_matching(visible, ...)`). The run engine already drops the tools of an app the person's role may not use; the skill selection gets the same list (`hidden_apps`).

## The consumers

| Consumer | Reads | Status |
|---|---|---|
| Claude Code / MCP bridge `tools/list` | `always_load` becomes `anthropic/alwaysLoad`; words and purpose become `anthropic/searchHint`; the purpose is the first words of the description; a declared tool is offered to the outside agent (its card is kept) | built |
| Built-in loop (other models) | `group_of` takes the declared group; an always-loaded tool is group `extra` (offered on every request) | built |
| Skill selection (F-ASSIST-03) | `skills::app_skills`: an app skill (named `app-id`) joins when its trigger words are in the request or its app is open, for visible apps; one place in the context | built |
| `tool_search` / `tools_list` | the words and purposes | planned, F-ASSIST-59 |
| Settings > Assistant tools page | the list of apps with their tools, approval class, capability and skills; a switch per app | planned, F-ASSIST-59 |
| Reachability gate (F-CHAT-100) | every app switch and feature has a declared tool; the ratchet reads the registry beside `chat-tools-required.txt` | planned, F-ASSIST-59 |
| Package install | `app.json` section checked at install, registered, removed with the app, signed with the package | planned, F-ASSIST-59 |

## First slice (this lane) and the migration order

Built: types, checks, registry, manifest reader, the bridge, group, skill selection, Tales (all its tools and the `stories` skill) and `app_open`. The hard-coded names in the bridge are gone. One found bug: `tales_story_add` was listed always loaded but never offered to the outside agent (the bridge's offered list had no name or prefix for it); a declared tool is now offered.

Order for the rest, one planned row per group: (1) F-ASSIST-60 Chat, Calendar, Files, Radio, Cameras (the everyday wishes: "add to my calendar", "play radio X", "show the camera"); (2) F-ASSIST-61 the Settings pages (about 40 chat settings tools, the group rule in `toolblock` moves into declarations); (3) F-ASSIST-62 the other SDK apps (PDF, Voice, Inbox, Disks, Doctor, Dash, Git, K8s, Store, Lab and the rest that write `tool_specs`). For each app: write `declaration()` from its specs, add the words for the wish tools, add one skill if the app has an order of steps, add the line in `toolreg_builtin::declarations`. A drift test per app: the declared names equal the spec names (see the Tales test).

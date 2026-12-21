# Manual run log, lane verify1216n, 2026-12-17

Machines: HP hp-t7 and Lenovo lenovo-105, both on pack 1216n (core 741dbf8b..., UI 94b48d3b...), signed in, at Home. Dev client on the real screens. Claude Code only through Chat's Model button, Haiku; Settings model (lemonade/qwen3-coder-30b) read only. Claude Code runs: 6 on the HP, session total about 0.75 USD (0.31, then +0.03, +0.04, about +0.36 with app_open, +0.01 pdf_create, +0.01). Lenovo: no run.

1. KI-37000: core log HP `auth check state=ready decided_by=vault env_from=person's home HOME=/home/admin`, Lenovo `state=ready decided_by=program_status ... env_from=person's home`. HP Chat: `agent: Claude Code · Haiku`, chooser `Claude Code (agent) ready`. Lenovo Chat: `Model: Claude Code · Sonnet`, chooser lists 6 Claude Code models. No 'sign in' text. Closed.
2. KI-37100: not provokable. Copilot is signed in (chooser ready) on both; chosen it on the HP, the bar read `agent: GitHub Copilot · Claude Sonnet 5.5`, no icon, no sentence. Left open.
3. KI-37300: chooser lists `Lemonade · 1 model` and `qwen3-coder-30b` under RECENT; picking it gave `model: lemonade · qwen3-coder-30b` (reset to the Settings model). New chat after a Claude Code chat still said `Ask anything. Claude Code answers.` Partly.
4. KI-36802 and the tool offer: log `apptools.publish admin 231 tools via the UI program` (no `of`), also with Tales open. Haiku listed tales_story_add, pdf_create, pdf_form_fill, pdf_info, pdf_open, pdf_output_status, pdf_text, pdf__pdf_view_*; ToolSearch found no tales_pdf, board_view_status, board_undo, chat_approvals_set; a board request got `display_board` and `dash__dash_boards` only. New bug KI-37500.
5. KI-36800: `app_open board` card read `Open Board?`, `Allow for this session covers:`, Allow once / Allow for this session / Deny (no Settings line). Allow once opened the AI IDE at the project chooser (no workspace; I did not open one), went Back. pdf_create with `/home/admin/verify1216n.pdf` showed the same card with a summary, Allow once, result `Saved ... (1 page, A4, 2 KB)`. File deleted.
6. KI-36201/36202/36200: not offered (see 4). KI-36801: not run.
7. KI-37301: RAG Ask, Agentic on, 3 documents: `Agentic · 7 of 12 searches · up to 3 rounds and 4 questions · 12 model calls · stopped: rounds spent`, answer with passages. Mode set back to Search. Closed.
8. KI-36000 (Lenovo): the Build group's Runs tile is the Agent history screen; right click gave only `Clipboard history...`; `Runs (new screens)` not found without a setting change. Not proven.
9. KI-35800 (Lenovo): chooser shows Claude Code and Copilot ready; stale state not seen. Unproven.

Cleanup: HP chat deleted (two-step), pdf removed, Agentic mode restored; both devices at Home. Camera, voice, Settings untouched.

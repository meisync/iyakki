# Manual run log, lane hpclaude, 2026-12-17

Machine: HP hp-t7 (pack 1216m), Chat model setting lemonade/qwen3-coder-30b untouched; Claude Code chosen for one chat with the Chat app's Model button (agent models list). The list row said "Sign in first" and a Login button (not pressed); the run still worked and the status line kept saying "sign in" (a stale status label). Dev client `iyakki dev --device hp-t7`; shots in the session scratch folder.

1. Chat, "Reply with the single word: ready": answered "ready" (about $0.28).
2. KI-36202: "use tales_pdf on the-red-kite-s-night-flight" (twice, once after `app_open tales`, card Allow once, Tales came up): Claude Code had no `tales_pdf` (ToolSearch empty). Audit line: "apptools.publish 150 of 231 tools taken, the rest do not fit via the UI program". Not proven. The app_open card showed "Always asks: a Settings change asks every time" with Allow once and Deny only (KI-36800 as before).
3. F-PDF-12/14: pdf_create (card with Allow once / Allow for this session / Deny; Allow once), pdf_info, pdf_output_status ran; pdf_open card, Allow once, "being opened", viewer not seen (KI-36900).
4. KI-36200: `chat_approvals_set` not offered to Claude Code; Auto is off for Claude Code by setting, so Auto-approve could not apply. Chip cycled by hand and returned to Ask first. Not proven.
5. Board (KI-36201): not run.
6. The chat was deleted (two-step). The file hpclaude-test.pdf stays in the chat work folder.

Not run: Board tools, chat_switches, CHECKUP, RAG, LAB, VOICE rows, pdf_output_set.

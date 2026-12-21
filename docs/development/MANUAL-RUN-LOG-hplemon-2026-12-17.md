# Manual run log, lane hplemon, 2026-12-17

Machine: HP hp-t7 (pack 1216m), Chat model lemonade/qwen3-coder-30b (set by the owner, not touched). Dev client `iyakki dev --device hp-t7`; screenshots in `~/iyakki-work/hplemon/shots/`.

1. `dev state` Home, `dock CHAT`, New chat, message field focused, prompt "Use your chat approvals tool (chat_approvals_status) ..." sent. Result: Thinking 25 s, then 144 s; `assistant_check` step "watchdog: the model was thinking for 120 s with no answer"; run stopped after two stalls (`a3.png`).
2. Prompt "Say hello in three words." Same result (`a5.png`).
3. On the build host: lab Lemonade pod running, keyless `GET /api/v1/models` answered 401 at once, pod log ends at the model swap (SIGKILL of the old llama-server at the time of step 1); GPU about 15 GB, 0% use. Server hung on the swap (KI-9541, KI-36500).
4. Chat deleted with Delete chat. No tool was called, no card appeared, no row raised. Not run: every other scenario of the brief (PDF, TALES, VOICE, approvals, Board, CHECKUP, RAG).

# Manual run log, lane hplemon2, 2026-12-17

Machine: HP hp-t7 (pack 1216m), Chat model lemonade/qwen3-coder-30b (owner's order, not touched). Dev client `iyakki dev --device hp-t7`; screenshots in `~/iyakki-work/hplemon2/shots/`. Lab server restarted by the owner before the retry (build host log: server start 21:57 UTC); the first message ("hello", about 14:01 PST) answered in 32 s, no hang.

1. Chat, `hello`: answered (model line `lemonade . qwen3-coder-30b`, first token 32 s). The old chat of the first try (12 messages) answered with `progress` that the chat is in the default approval mode. No approval mode changed.
2. PDF: "Make a PDF file called hp-lemon-test.pdf ... Use your pdf_create tool." The model called `pdf_create`; card `Approval needed . pdf_create` (A4, 18 characters, path in its work folder), Allow once (my own request); audit `agent.tool pdf_create:approved:user`; `Saved ... (1 page, A4, 2 KB, 0 pictures)`; `list_dir` showed the file; `pdf_info` returned 1 page, Title hp-lemon-test, Creator IYAKKI, 595 x 842 points. `pdf_output_status` was asked for 3 times: not in the list (group Settings); the run with the Settings group failed with the context error 64.4 k > 52.7 k (KI-36801).
3. Tales from Chat: asked for `tales_library_list`; the model called `tales_story_add` (3 times, denied each time, audit `tales_story_add:denied:user`). Asked for `tales_story_status`: model said not offered, tried `app_open tales` (allowed once in a run asked for opening Tales, denied in another). KI-36800, KI-36802.
4. Tales page (opened by `app_open`, allowed): idea box "A very short story, two sentences, about a red kite." -> Plan, Write (qwen3-coder-30b, 165 words), Draw (picture 1 failed: image generation not served over the UI socket, then SVG for both pictures), saved to ~/Stories/the-red-kite-s-night-flight, read aloud started with the bar "Reading part 6 of 6 . words aligned" and the sentence lit. Stopped, Back. KI-36803. The story folder was left on the device.
5. Chat, `chat_switches` (read): model loaded every tool group with `more_tools` until the request passed the server context; error shown, no answer.
6. All chats of the HP deleted (Your chats dialog: Delete (D), then Delete (Enter)).

Not run: pdf_output_set, Board tools, VOICE, CHECKUP, RAG, LAB with a model, stock news mood, approval mode change (forbidden by the brief).

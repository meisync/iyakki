# Manual run log: hpvision (2026-12-17, HP hp-t7, dev client)

Server: Lemonade at the home server, /api/v1/models (key from a 0600 temp file, shredded; never printed).

Models served (10): Gemma-4-E2B-it-GGUF [chat, tool-calling, vision, llamacpp], Qwen3.5-4B-MTP-GGUF [chat, vision, tool-calling, mtp], LMX-Omni-5.5B-Lite [collection.omni], SD-Turbo and SDXL-Base-1.0 [image, sd-cpp], Whisper-Tiny [transcription, realtime-transcription, whispercpp], kokoro-v1 [tts, kokoro], qwen2.5-coder-14b, qwen3-8b, qwen3-coder-30b [custom, chat, tool-calling].
NOT served: qwen3-vl:8b, qwen3-coder:30b under that name, nomic-embed-text or any embedding model (those are in the Ollama store, not in Lemonade). No Lemonade or pod change was made.
Audio paths: POST /api/v1/audio/transcriptions and /api/v1/audio/speech answer 400 to an empty body (they exist; 404 would mean absent).

Adding the models: no dev route adds a model to an existing provider (`config provider add` would replace it and its model list). Used Settings > Models > Test on the provider `lemonade` (reads the list, saves it; "connected in 37 ms, 10 model(s) available"). Chat's chooser then listed all 10. model.vision, model.tidy, model.embedding unchanged (empty).

Chat: Model button, Qwen3.5-4B-MTP-GGUF, message "Reply with the single word ready". No answer: assistant_check "watchdog: the model was thinking for 120 s with no answer", then "Choose another model". Direct requests for Gemma and Qwen3.5 also timed out at 150 s. Chat deleted. FINDING KI-37900: the pick changed model.chat; restored to lemonade/qwen3-coder-30b (verified with dev config get).

LAB: Picture shows "Model: SD-Turbo on lemonade"; Vision shows "Model: Gemma-4-E2B-it-GGUF on lemonade" (before: none). Settings > Models says the Vision model is automatic and refuses to send a camera picture to the lemonade host because it counts as a cloud service unless chosen explicitly. No camera photo taken, no description run (server not answering).

RAG embedding: not served, nothing to list.
HP left at Home.

## Retry after the Lemonade pod restart (18:44)
- LAB > Vision > Camera: "This computer has no camera the Lab can use." (KI-37903), although the CAMERA tile works.
- CAMERA tile, shutter: one 198 KB JPEG saved in Pictures. LAB > Vision > From a file (path typed in the field) took it as the picture; Describe this picture + Ask with Gemma-4-E2B-it-GGUF opened the card "Send this to another computer?" (picture and question go to lemonade, the network). That consent card was not answered (lane rule), so no description was made and no time was measured. Cancel pressed, photo deleted, HP at Home, model.chat unchanged (lemonade/qwen3-coder-30b). The Chat turn on Qwen3.5 was not run (step 1 did not work).
- Numbers of F-SDK-1064 / F-SDK-7425 unchanged (no description ran).

## Second retry (18:56, owner: "you own consent")
- New camera photo from the CAMERA tile (1280x720, 194 KB), LAB > Vision > From a file, Describe this picture, Ask, consent card Send (answered by the lane on the owner's order).
- Gemma-4-E2B-it-GGUF on lemonade: HTTP 200 in 11 s, 274 tokens in, 918 out; picture sent as 1024x576, 924 KB. Answer (descriptive): an interior room or storage area, a large bright blue plastic bin in the lower left, green or teal patterned curtains behind it, a wooden shelf in the background, a plain white wall with many small dark hooks on the right and a tan upholstered chair, casual cluttered look, bright light. It matches the camera scene.
- Photo deleted afterwards.
- Chat turn: meant for Qwen3.5-4B-MTP-GGUF, but the tap landed on LMX-Omni-5.5B-Lite (KI-37904) and the pick overwrote model.chat (it read lemonade/LMX-Omni-5.5B-Lite afterwards). "Reply with the single word ready": no answer in 120 s (watchdog), Stop run pressed, chat deleted. /api/v1/models then did not answer in 15 s: the server hung again. The pod was not restarted.
- model.chat restored to lemonade/qwen3-coder-30b and verified with dev config get. HP at Home.

## Lane hpdev2 (2026-12-17, ~19:55 local, HP hp-t7)
- model.chat read lemonade/qwen3-coder-30b before and after (unchanged); model.vision lemonade/Gemma-4-E2B-it-GGUF; the Lemonade server answered 401 (alive).
- Lab > Vision opened with Gemma-3-4b-it-GGUF on lemonade-local; the chooser listed 3 models (no search field with so few); picked "Gemma-4-E2B-it-GGUF on lemonade" by its label; the Model line then read "on lemonade (remote, the network)". model.chat was not overwritten this time.
- Picture: one 1280x720 camera photo (190 KB), path typed in From a file, deleted afterwards.
- Describe this picture: Lab log line "lemonade / Gemma-4-E2B-it-GGUF 1 picture (922 KB) ... HTTP 200 6.4 s [274 tokens in, 799 out]", picture sent as 1024x576. The card "Send this to another computer?" showed about 20 s; the owner approved it and saw the answer on screen (owner-confirmed). Ask to answer on screen about 30 s, of which 6.4 s was the model.
- Answer: an indoor photo of a man in a utility room, teal hooded top, a bright blue bin lower left, wall with hooks on the right.
- UI: 12 state polls every 3 s, 11 answered at once, one "screen did not answer in time" (KI-38110); no `ui stall` line in the system log (0).
- Local model run: skipped (one odd poll, and /proc/pressure is outside what the dev client may read on this machine).
- Tasks 3 and 4 (Claude Code turn, KI-37906): see below.
- Task 3: Chat agent chooser showed "Claude Code (agent) ready" (Claude Code already signed in; Login not pressed). Opened Tales, AI IDE (workspace hp-demo) and Chat; chose Claude Code Default (model.chat stayed lemonade/qwen3-coder-30b); asked for the tools whose name contains 'tales' or 'chat'. Answer after about 1 to 2 minutes (status line: ~41k tokens, $0.33): two tools, tales_story_add and shell__tales_show; none with 'chat'. Core audit: `extagent.start` and `extagent.shell_shim` only, no `extagent.offer` (KI-38111); tools_list find=tales_pdf not run (no dev route to call it found). The chat text itself is hidden from the dev client (private app), read from a screenshot.
- Task 4 (KI-37906): Home pressed after Tales, AI IDE and Chat; dev state answered Home twice 5 s apart and a screenshot drew normally; not reproduced in this order (Tales was left several app switches earlier). `ui stall` lines: 0. pad trace shows only old pinch lines.
- The test chat "List the tools..." was left in Chat's list on the HP; HP left at Home; no keys printed.

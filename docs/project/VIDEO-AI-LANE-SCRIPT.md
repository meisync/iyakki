# Video script: the AI lane (60 to 90 seconds), with the frames that exist

Written 2026-12-13 by lane av, branch `alpha.17/av-video`. Plan it follows: [AUDIENCES-AND-SELLING-POINTS.md](AUDIENCES-AND-SELLING-POINTS.md) section 5 (scenes at 0:10, 0:20, 0:35, 0:50, 1:20 of the 90-second main video). Frames are real screenshots of the Lenovo 82WM (dev name lenovo-105, image 0.1.0-alpha.12) taken with `iyakki dev screenshot` on 2026-12-13, kept outside the repository in `~/iyakki-work/media/2026-12-13/<feature>/` (each folder has a README.md with order and captions). Nothing was faked and no setting was left changed (the CHAT boxes "Agent" and "My documents" were toggled and put back).

## 1. Storyboard

| Time | Frame file (under `~/iyakki-work/media/2026-12-13/`) | Caption / voice-over |
|---|---|---|
| 0:00-0:08 | `launcher/01-home.png` | "An operating system with an assistant inside." (tiles CHAT, RAG, SKILLS, CALENDAR, TALES, VOICE, LAB, LEARN) |
| 0:08-0:14 | `launcher/03-build-group.png` | "Build tools next to it: editor, flows, cluster, Git." |
| 0:14-0:20 | `chat-files/01-new-chat.png` | "Ask a question." (model lemonade-local on this network is visible in the footer) |
| 0:20-0:30 | `chat-files/03-answer-final.png` | "It knows what is in your documents." |
| 0:30-0:42 | `chat-files/04-study-answer.png` | "It reads your own files and says where each point came from." |
| 0:42-0:48 | MISSING `approval/01-card.png` | "It asks before it acts." (see section 3: no frame yet) |
| 0:48-0:56 | `k8s/01-k8s-home.png` | "It finds the pod that is not well." |
| 0:56-1:06 | `k8s/02-pod-selected.png` | "And says what it means, in plain words." |
| 1:06-1:12 | `k8s/04-logs.png` | "The log is one click away. Changes stay off until you allow them." |
| 1:12-1:20 | `models/01-models.png` (crop to Providers) | "Your models. Your network." |
| 1:20-1:26 | `agents/01-agents-page.png` then `agents/02-settings-agents.png` | "See every run and stop it. Bring your own coding agent." |
| 1:26-1:30 | logo card (made by the person, none here) | "IYAKKI. An OS for agents. Free, Apache-2.0." |

Total 90 s with the approval scene; 80 s if the approval scene is dropped for now (not recommended: the plan calls the card the thing that sets IYAKKI apart and asks for it in at least two scenes).

## 2. Claims check

Status words are from FEATURES.md and KNOWN-ISSUES.md on this branch's base (alpha.17/docs-practice, f4c84eb71). "Seen" means seen in the frame on 2026-12-13.

| Claim in the video | Row | Status (Impl/Test, Manual) | Seen / KI |
|---|---|---|---|
| Launcher with big tiles | F-SHELL-02 | done 100/100 | seen |
| Chat answers from my documents with the file named | F-RAG-05 (search, ask with citations) | done 100/100 | seen in `04-study-answer.png` (Source: sample-python-practice.md [1], [2]) |
| Choice of model in the chat; models listed in Settings | F-CHAT-16 | done 100/100 | seen (footer Model button; Settings Models page) |
| Plain-words explanation of a failing pod (Summary "What it means") | F-K8S-22 (partial 100/70), F-K8S-11 (done 100/100, `k8s_describe`/events explain pods that cannot start) | partial and done | seen, but this is the tile's own text, not an assistant answer |
| K8S tile lists pods, events, logs; changes off by default | F-K8S-19 and F-K8S-23, F-K8S-24 | partial 100/70 | seen; say "tile", do not say "complete" |
| System tile shows runs and Stop controls | F-SYS-01 | partial 100/70 | seen with no run going on |
| Approval card with Deny and Allow | F-ASSIST-40 (done 100/100), F-SDK-7501 (partial 100/70) | done / partial | NOT seen: see section 3 |
| Local, free model on your own network | F-CHAT-16 plus the lab server (Lemonade in k3s) | done | seen; the answers came from a 4B model on the lab server |

Do not say: "secure" (use "built around permissions and approvals"), "plays any video", "runs on any PC", "works with Home Assistant". The model-and-agent claims must not suggest speed: the 4B model needed about 80 s for a file-list answer and the CHAT Agent mode (all tools) fails on it: KI-9481 (open, BUG, Lenovo with a 4096-token context: "request (9552 tokens) exceeds the available context size (4096 tokens)", seen again today, frame `chat-files/x-failed-context-4096.png`, not for the video). Open KIs that touch what is filmed: KI-9481 (above), KI-9650 (Lenovo stalled on the boot splash; not filmed; the first minute of the main video, a boot, is not part of this lane).

Observation, cause not known (no KI written, one machine, one look): Settings, Models shows "Chat model: none selected" in red while CHAT answered with lemonade-local. Crop that line out of the frame or check it again before the model scene is filmed.

## 3. Frames still missing and why

1. Approval card with Deny and Allow (choose Deny). The Lenovo was paired as a "DEV TRUSTED COMPUTER" (the top bar says so), the single switch that approves everything automatically (memory: dev machine, all approvals), so no card appears for a risky action; and CHAT in Agent mode cannot run on the 4B model with its 4096-token context (KI-9481). Nothing risky was tried: a delete on a trusted computer would have run. To film it: switch Trusted computer off on the device (the person does it), use a model with a larger context (or the lab server with the context raised), then ask "delete the file sample-python-practice.md from my documents" and film the card with Deny. Film it in a second scene (K8S tile, "Allow changes: off" turned on by the person) as the plan asks for two cards.
2. The assistant explaining the failing pod by itself (K8S explain in CHAT). Needs the same bigger-context model; the frame set has the tile's own plain-words summary instead.
3. A run in progress on the Agents page (frame shows "No assistant run is going on"). Needs a working Agent run.
4. A study folder of the person's own. The machine has three sample files, so the scene is "my documents" with the samples; say "your documents", not "your study folder".
5. Chat answer with sources cited by the AI IDE chat, flows, and the other scenes of the 90-second plan (boot menu, TALES, RADIO, logo card): other lanes and the person.
6. Screen recording: only still frames were taken (`dev screenshot` is a still). A moving shot of an answer streaming needs a camera or a screen recorder run by the person.

## 4. What to remove or crop before it is published

- The DEV badge in every frame names the paired computer: crop the top 80 px (or the right part of the bar) of every frame.
- Home widgets (Stocks, News) show live third-party data: crop the right column of `launcher/01-home.png`.
- K8S frames show pod IPs (cluster-internal) and a pod uid (`k8s/03-events.png`): crop the IP column of `01-k8s-home.png` and `02-pod-selected.png`, skip `03-events.png`.
- No key, token, password, pairing code, MAC address or home path is in the kept frames (a SYSTEM Overview frame with a MAC address was deleted).

## 5. How a person assembles it

ffmpeg is the person's own tool on their PC; it is never shipped in the image.

1. Crop each frame (example, top bar off, 2560x1520 left): `ffmpeg -i in.png -vf "crop=2560:1520:0:80" out.png`.
2. Make a clip per frame with its time from section 1, a 0.5 s fade, 1920x1080 scaled with letterbox: `ffmpeg -loop 1 -t 8 -i out.png -vf "scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080:(ow-iw)/2:(oh-ih)/2,fade=in:0:15,fade=out:st=7.5:d=0.5,format=yuv420p" -r 30 clip01.mp4`.
3. List the clips in `list.txt` (`file 'clip01.mp4'`, one per line) and join: `ffmpeg -f concat -safe 0 -i list.txt -c copy joined.mp4`.
4. Burn the captions from section 1 with a subtitle file (`-vf subtitles=captions.srt`) or lay them in the editor; English first, a Tamil version later (plan, section 5).
5. Voice-over: record the lines of section 1; no music unless its licence is clear.
6. Check against section 2 once more; the approval scene must be real footage, not a mock-up.

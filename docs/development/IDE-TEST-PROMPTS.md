# IDE and chat test prompts

Prompts the owner gave for testing the IYAKKI OS chat and the AI IDE end to end. Each one is submitted as written to the chat on a
device; the run is followed step by step (approvals, tools used, time per step, where it got stuck) and the result goes into a
branch `next/device-<name>` with rows and known issues. Add new prompts at the end with the date and the owner's words.

## 1. Repo to a running service in k3s, reachable from outside (2026-12-19)

> given a repo: https://github.com/ar191411/RealTimeChat
> analyze
> start the service in k3s
> make it accessible outside the iyakkios machine (using the map port feature)
> on the map port util, we have option to load custom cert or genselfsigned cert and load.

Checks: the chat clones into an IDE workspace; analyses the repo; builds and starts it in the person's dev namespace (no privileged pod);
the map port feature makes it reachable from another computer (curl from the PC); the map port util offers a custom certificate or a
generated self-signed one, loaded for the service. Third-party code runs only inside the isolated pod. First run: lane
`next/device-realtimechat` on the HP (build k2).

## 2. A feature off the repo's own board (2026-12-19)

Open the IYAKKI OS repo as the IDE workspace; the Board shows all rows with progress, test numbers and dependencies
(spec: FEATURE-BOARD-FORMAT.md); give the model feature F-CHAT-102 (`show_image` takes an https link); it works it test first and
reports with Claude as the model. Brief: ~/iyakki-work/briefs/IDE-FEATURE-TEST-2026-12-19.md.

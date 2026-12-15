# Round 2 run log, lane 1, lenovo-105 (Legion Pro 5, NVIDIA + AMD, image alpha.12, 2560x1600), 2026-12-14

Client: a static `iyakki` copied to `~/iyakki-work/r2/lenovo-105/`; own dev home `~/iyakki-work/dev-home-lenovo-105`. UI program: first `/usr/bin/iyakki-ui` (old), after the patch `/run/iyakki/live/ui-6650f7b9ed83/iyakki-ui` (a non-standard build with a glibc shim: no crash or odd drawing seen apart from the findings below).

## Scenario runs (`./run.sh device-ui`, runs under `~/iyakki-work/devtest-runs/r2-lenovo-105*`)
| Run | Result |
|---|---|
| old UI, all 18 existing scenarios | 4 pass, 11 fail/error, 3 skipped: the classic Settings scenarios cannot find their pages because Settings here is the SDK version (not my group); `ide-panel-and-terminal` text TERMINAL not found |
| old UI, 16 new scenarios (lane 1) | all PASS after two harness fixes (`assert_text` also reads the state text and button labels when OCR misses small text on a 2560x1600 screen; `wait text=` added where a table loads late) |
| patched UI, 22 lane-1 scenarios | 21 PASS, 1 FAIL: `model-picker` (KI-12105) |

New scenarios (dist/devtest/scenarios): store-tabs-walk, store-installed-controls, store-publishers-official, store-setup-sections, store-setup-hardware-page, store-setup-services-page, store-setup-model-host-guide, store-setup-open-lemonade, k8s-pods-view, k8s-refresh, k8s-kind-nodes, git-app-hosts, git-local-repo-changes-history, ide-git-tab-clone-dialog, chat-open, tales-write-form, tales-library-tab, settings-models-page, settings-agents-and-assistant-pages.

## Fix proofs on ui-6650f7b9ed83
* KI-10301 proven: cards say `Not recommended: ...` and `Guide · Not recommended`.
* KI-10040 review half proven (Kokoro installed in Lemonade, Remove Lemonade review names the data choice before Remove); final Lemonade removal not pressed. Kokoro installed and removed again by hand: machine as found.
* Tales two-pane layout with compact chips: seen (screenshot tales-new.png); overlapping headings found (KI-12103).
* KI-10101 NOT fixed on the device (KI-12104).
* Not run here (not my group or no way to prove): Settings theme, switch-row swipe, Manual tests list, sound test, Calendar header, SAMPLE typing.

## Found
KI-12101 to KI-12106 (see KNOWN-ISSUES.md). Left as found: a stray branch `r2-lenovo-105` in the lane repository; Store search box cleared; NVIDIA stack untouched.

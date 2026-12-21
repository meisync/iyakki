# Branch registry

One place that says which branch holds which work, so nothing is lost and a change can be found by its name.

## Naming convention

`<kind>/<area>-<topic>`, lower case, words joined with `-`.

| kind | meaning |
|---|---|
| `integration/` | a merge line (`integration/beta.2-m3` takes finished lanes; `integration/beta.3` is the frozen gate cut) |
| `lane/` | an agent lane whose result is merged the same day into the merge line |
| `next/` | work done in parallel that is NOT merged into the current line; reviewed and merged in the following week |
| `gate/` | a fix made only to pass a gate on a frozen head |

The area is the part of the product (`mobile`, `fabdec`, `mic`, `learn`, `k3s`, `sdk`, `core`). The topic says what changed. Every branch is listed below with its base commit, its worktree folder under the shared work folder, its state and what to check after merging. A lane adds its own line when it starts and the lead updates the state when it ends.

## Open branches (not merged yet)

| Branch | Base | Worktree folder | State 2026-12-18 | What it holds / what to check |
|---|---|---|---|---|
| `next/mobile-workspace-feature-browser` | `62aa417ea` | `lane-mobA` | first commit `f9ea738ce` (protocol parts over fakes: browse.* and features.* calls, rows F-MOB-176..189, plan section 18); then commits `414dbd371` (F-MOB-182 core side over the files port) and `04cfa19ee` (F-MOB-180 phone side, KI 43600); partial ceiling 2645 on this branch; then `136c838fd` (phone screens F-MOB-181/188 over fakes) and `2e06c7b0a` (Run/Open row-to-call map F-MOB-187, KI 43601); partial ceiling 2647 on this branch; then `a32dbd330` (page and app ask for the tiles: `?tiles=1`, setting Phone tiles (experimental), node checks; the rebuilt `iyakki-mobile-apps.wasm` came from a Mac and MUST be rebuilt on the AMD PC at merge, KI 43602); then `91298d1f4` (KI 43602, parked F-MOB rows triaged: F-MOB-92 partial 100/50, plan section 18.5; ceiling 2648). Branch complete for now | mobile workspace browser and feature browser tiles; phone run is the owner's (F-MOB-189); partial ceiling rises 2634 to 2643 on this branch |
| `next/mobile-agents-owner-inbox` | `62aa417ea` | `lane-mobB` | first commit `25bc2934c` (inbox merge, reply as one agents.tell, master/slave talk, over fakes; rows F-MOB-190..199, plan section 18); second commit `1dbf8c199` (F-MOB-194, 196, 198 over fakes, real red and green runs); partial ceiling is 2641 on this branch | mobile agent chat (master and slave) and the questions waiting for the owner; partial ceiling 2634 to 2638 on this branch (the two mobile branches both raise it: sum the raises when merging); red run of the first commit was lost, later items show it |
| `next/fabdec-input-fw-redactor` | `a23a724fa` | `lane-fabimpl` | finished 2026-12-18: D-FABLE-01..04, 06, 08, 10, 11 done over fakes (D-FABLE-15 skipped, code contradicts it); KI 43750..43753; device runs needed: KI 6522 plain-http key refusal, KI 7701 VPN doctor, KI 43751 self-signed git pin | check: merge after the cut; 25 agent lib tests fail on Mac only, base not compared |
| `next/mic-sound-rows` | `62aa417ea` | `lane-micA` | done, commit `354fff3ec`; no row raised: the speaker-to-microphone loop did not close on the HP (KI 43500, KI 43501). Needs a person to speak one sentence at the HP in Voice > Dictate | microphone and sound rows on the HP after the mic link repair; settings it changed are listed in its report |
| `next/rows-lenovo-p0` | `0cd93e470` | `lane-rowsP0` | running, due Sat 2026-12-19 18:00 | Manual `none` rows of ~/iyakki-work/manual-none-part0.txt (every 4th row, 297 rows) run on the Lenovo; skipped ids in rows-skipped-rowsP0.txt; KI 44000..44099 |
| `next/rows-macmini2018-p1` | `0cd93e470` | `lane-rowsP1` | running, due Sat 2026-12-19 18:00 | part1 (296 rows) on the Mac mini 2018; KI 44100..44199 |
| `next/rows-macmini2014-p2` | `0cd93e470` | `lane-rowsP2` | done, last commit `8689790b4`: F-GIT-01 and F-BOOT-27 to 100, 8 rows noted on the real device; 286 rows not run because the mini has no screen, no dev cluster and a non-root shell (skip list rows-skipped-rowsP2.txt to be reassigned to machines with screens) | part2 (296 rows) on the headless Mac mini 2014; KI 44200..44299 |
| `next/rows-amdpc-p3` | `a849fa7a2` | `lane-rowsP3` | finished 2026-12-18: F-FILE-14 and F-SDK-142 ->100, F-SYS-09, F-SYS-05, F-K8S-02 ->70 (parts only, lead may veto the last three), ceiling 2632; FLAC fix KI 44300 (code), KI 44301 open; 289 skipped | check: merge after the cut; FLAC fix is a code change worth taking early |
| `next/rows-hp-p4` | `7a4e9cca2` | `lane-rowsP4` | finished 2026-12-18: 13 rows 50->70, 15 noted, 323 skipped (rows-skipped-rowsP4.txt); KI 44400, 44401 | check: merge after the cut, sum ceiling |
| `next/rows-lenovo-p0` | `fcb24539a` | `lane-rowsP0` | finished 2026-12-18: F-DEV-02 ->100 (ceiling 2633), 3 scenario fixes, KI 44000; 288 skipped | check: merge after the cut |
| `next/rows-hp-p6` | `846a0d8fb` | `lane-rowsP6` | finished 2026-12-18: F-FW-08 ->100 (ceiling 2633), F-MODELPICK-02 and F-STUDY-04 ->70, 279 skipped, no KI; F-DRIVERS-50 possible bug unfiled | check: merge after the cut |
| `next/rows-lenovo-p7` | `7b9b3d4ec` | `lane-rowsP7` | finished 2026-12-18: 9 rows 50->70 (F-IDE-02, F-DATA-07, F-SHELL-43, F-IDE-13, F-IDE-24, F-MODELPICK-01, F-DEV-38, F-BOOT-36, F-STUDY-04), 25 noted, 289 skipped; KI 44700..44704; Lenovo rebooted once by mistake | check: merge after the cut; F-IDE-02 and F-STUDY-04 also raised on other branches (same value) |
| `next/rows-cargo-p5` | `550c66a78` | `lane-rowsP5` | finished 2026-12-18: 283 rows noted (Mac cargo runs, no Test raised), 11 skipped; KI 44500 (Browser overlap at largest text, check on AMD PC), 44501, 44502; only FEATURES.md and KNOWN-ISSUES.md changed | check: merge after the cut |

## Merged into `integration/beta.2-m3` on 2026-12-18

`lane/sdk70c` (rows 6708, 9948, 9910), `lane/sdk70d` (7802, 624c, 3505, 7405, KI 43100), `lane/sdk70e` (7432, 7490q, 2491, KI 43200), `lane/sdk70f` (3024, KI 43300), `lane/hpSDK` (443, 8995, slider fix KI 42700), `lane/pack1216r` (pack 1216r, voice `tile.wasm`), `lane/k3sreal` (F-SDK-32 real k3s test), `lane/learnpic` (lesson pictures off by default, `learn.lesson_pictures`), `lane/fabledec` (the decisions page only), earlier: `lane/qsdkA`..`qsdkE`, `qapps`, `core70s`, `mini18sdk`, `qmodel`, `qmodel2`, `appsA`..`appsH`, `hwPair`, `hwLen`, `lenSDK`, `coreAMD`, `gatefix`, `threat`, `fix411`, `appsk8s2`.

## Not merged on purpose

`lane/instbridge2` is merged only into `integration/beta.3` at the 21:00 cut on 2026-12-18.
| `next/rows-amdpc-p8` | `e2ac61e87` | `lane-rowsP8` | finished 2026-12-18: no row raised, 289 skipped with reasons (rows-skipped-rowsP8.txt); webservice-test.sh PASS on loopback | nothing to merge; branch can be removed |
| `next/rows-macmini2018-p1` | `aad62075f` | `lane-rowsP1` | finished 2026-12-18: F-K8S-25, F-K3S-29, F-TOK-01, F-IDE-02 ->70; KI 44100, 44101; ~210 rows not reached | check: merge after the cut; leftover rows go to P9 |
| `next/rows-macmini2018-p9` | `072912808` | `lane-rowsP9` | finished 2026-12-18: F-DEVMODE-10 and F-BROX-06 ->100, F-LAUNCH-25, F-TOK-01, F-IDE-02, F-IDE-24 ->70 (F-TOK-01/F-IDE-02/F-IDE-24 also raised on other branches, same value); KI 44900..44902; ~208 rows not reached | check: merge after the cut |

| `next/rows-hp-p10` | `da4d44202` | `lane-rowsP10` | finished 2026-12-18: F-SDK-2492 ->100, F-LINWIN-03, F-RADIO-07, F-RAG-09, F-BROW-79b, F-AI-15 ->70, 82 skipped; KI 45000..45004; HP rebooted once (killed udhcpc by mistake) | check: merge after the cut; lane downloaded EasyList filter lists (data, removed) |
| `next/rows-lenovo-p11` | `8fc7541b3` | `lane-rowsP11` | finished 2026-12-18: 16 rows 50->70 (F-SDK-326, F-PQ-01, F-LAB-05, F-GIT-07, F-SDK-9970, F-SDK-9970c, F-SDK-7801, F-SDK-140, F-LINWIN-05, F-LINWIN-06, F-CHAT-101, F-RAG-08, F-STUDY-03, F-GIT-20, F-STUDY-01), F-SDK-1842 0->30, 67 skipped; KI 45100 (LINUX WINDOW Stop leaves processes), 45101 | check: merge after the cut; Lenovo has leftover processes from KI 45100 |
| `next/rows-macmini2018-p12` | `00fad0fd8` | `lane-rowsP12` | finished 2026-12-18: F-SHELL-57 ->100 (ceiling 2633), 5 rows noted, 201 skipped; KI 45200 (Test the voice: system_speaker is a NOT_SERVED stub) | check: merge after the cut || `next/fix-ui-bugs-a` | `6f825278e` | `lane-fixA` | running, due Sat 2026-12-19 12:00; fixes KI 44900, 44901, 44902, 44701, 44700 (test first, no Test change) | check at report |
| `next/fix-ui-bugs-b` | `7522667fb` | `lane-fixB` | finished 2026-12-18: KI 45200, 45001, 45000, 44703 fixed in code (red+green), 44702 skipped (needs device); merged into integration/dec20; Linux real compose test not run | check: device runs for the four fixes |

| `next/fix-touch-rearm` | `faa587bed` | `lane-fixC` | finished 2026-12-18: two/three finger sweep re-arms (KI 45300), long-press menu opens at 600 ms while held (KI 45301), pinch zoom in/out code symmetric (no change); merged into integration/dec20; 3 sdktouch/sdkapps shell tests fail on the unmodified tree too | check: owner tests on the HP (F-DISP-16, F-DISP-11, F-DISP-17) || `next/rows-lenovo-p13` | `6a355429e` | `lane-rowsP13` | running, due Sat 2026-12-19 06:00; 24 model/chat-tool rows on the Lenovo with local Qwen3-VL-4B; GPU firmware install by owner expected ~18:25; KI 45400..45499 | check at report |

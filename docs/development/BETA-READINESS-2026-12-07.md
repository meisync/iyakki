# Beta readiness, 2026-12-07

**For:** the owner, and the lead who runs the Friday 2026-12-11 cut.
**You will get:** each beta criterion with its state and evidence, the open owner decisions, the open bugs by area, the numbers against the targets, and a recommendation.

Written from branch `alpha.15/lane-betacrit` at `afce831ec`. Numbers: `python3 dist/features/progress-stats.py`, run 2026-12-07 (parked rows left out, 52 of them). No FEATURES.md or code was changed. "Met" needs evidence in the repository; "unknown" means the repository holds no record either way.

## 1. Short answer

Beta is not reached. None of the eight gates in `docs/development/BETA-GOAL.md` is met on repository evidence. Gates 1 and 2 are measured and short (Impl 97.6 against 100, Test 61.5 against 75). Gates 3 to 8 are unknown or not met: there is no candidate gate result, no hardware run of the candidate, no upgrade or rollback proof, and the public repository switch has not happened.

The Friday cut can honestly claim a release candidate with a written known-issues list. It cannot claim a finished beta under the written definition without the owner's waivers.

## 2. The beta criteria (BETA-GOAL gates 1 to 8)

BETA-GOAL is a draft dated 2026-11-21, marked "for the owner to confirm". D-BETA-1 (2026-12-06) makes the Friday cut the first beta, but does not confirm these gates.

| Criterion | State | Evidence | What closes it | Who |
|---|---|---|---|---|
| G1 Impl 100% on every active row | not met | progress-stats: all rows Impl 97.6%, 153 rows under 100; MOB 74.2% (19 rows under 100); F-ARCH-08 and F-BOOT-11 are planned 0/0 | finish the 153 rows, or the owner re-scopes; `--gap` lists them | lead (code); owner (scope) |
| G2 Test 75% or more, by level | not met | all rows Test 61.5%; apps 52.0%, SDK 52.9%, CORE 70.5%; 1299 rows at 70 or more | real-run sweeps, conformance harness, QEMU scenarios; QEMU never gives rung 100 | lead; hardware runs for the 100s |
| G3 Release gate green on one commit, no flakes, licence check, CI green | unknown | no alpha.15 gate result in the repo; `docs/development/SMART-GATE.md` says `release-green --smart` has not run end to end (row F-QA-18); `dist/release/known-flaky.txt` exists; licence check failed in the last recorded run (BETA-CHECKLIST gate 7); `.gitea/workflows/ci.yml` exists, no run recorded | full gate on the candidate commit; clear the licence REVIEW rows (F-QA-06, 38 rows) | lead; owner for F-QA-06 |
| G4 Candidate image on the four machines and Apple Silicon VM, Manual tests tab, every BUG closed or listed | not met | no alpha.15 image on hardware yet: HP (KI-5880, KI-5881, KI-5800), Lenovo (KI-5820), MacBook Pro 14,1 (KI-5861) ran alpha.15 builds for single checks; KI-5921: the two test machines run older images than the build named. Mac mini 2014 booted a lean image; its Wi-Fi has no driver (KI-094, waived W11). Apple Silicon: VM recipe brought k3s Ready on an M6 Mac 2026-11-19 (F-APPLE-02, Impl 74, Test 50). 113 BUG entries in KNOWN-ISSUES.md | install the candidate on each machine and the VM; close or list each BUG with a workaround | hardware run: lead with the owner present |
| G5 Upgrade and rollback proven (signed update path, power cut leaves a bootable machine) | not met | F-UPD-01, -02, -04 partial (Test 70); F-UPD-03 deprecated; no fault-injection run in the repo; BETA-CHECKLIST gate 11 failed (no alpha fixtures, `--update` not proven). The owner deferred rollback on 2026-10-20 (BETA-CHECKLIST), which is a deferral, not a pass | QEMU fault-injection runs, one signed update and rollback on hardware, or a written deferral | lead; owner (deferral) |
| G6 Security: socket binds the acting person, five-layer doc matches code, no secret in logs, keys outside repo, SBOM and licences regenerated | not met | F-SPLIT-09 partial (Impl 100, Test 50): the SEC3 bind and ticket (D-SEC3-BIND, D-SEC3-TICKET) are the open part; F-QA-11 (signing key made offline) and F-APPSTORE-02 (official root key) still open; SBOM and licence file not regenerated since the Cargo.lock change (BETA-CHECKLIST gate 7) | close SEC3; regenerate SBOM and THIRD_PARTY_LICENSES from the tag; owner makes the keys | lead (code); owner (keys) |
| G7 Documents: install, recovery, known limits, experimental things labelled | partly | `docs/INSTALL-GUIDE.md`, `docs/RECOVERY-GUIDE.md`, `docs/KNOWN-LIMITS.md` exist; `SECURITY.md` has no `OWNER: fill in` placeholder now (BETA-CHECKLIST, October, had three); KNOWN-ISSUES.md header still says "Open: BUG 1" (the file has 113 BUG entries); experimental labels (wake phrase, client family) not checked in the repo | refresh the KNOWN-ISSUES header; check the labels in product and site | lead |
| G8 Public repository: GitHub primary (history audited), CI green, templates, contributing and security policy | not met | `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `.github/ISSUE_TEMPLATE`, `pull_request_template.md` exist; ALPHA-8-DECISIONS line 51 puts the GitHub switch after the beta gate 8 checks; no switch or history audit recorded | history audit, then the switch; CI run on the candidate | owner (switch); lead (audit) |

## 3. Other beta criteria named in the beta documents

These come from `docs/BETA-SCOPE.md` (exit criteria, dated 2026-10-19, 548 rows; now 2944 rows) and `docs/project/BETA-CHECKLIST.md` (gates 1 to 12, dated 2026-10-27). The scope list is out of date, so class counts are not used here.

| Criterion | State | Evidence | What closes it | Who |
|---|---|---|---|---|
| 14 consecutive green CI days (SCOPE 6, CHECKLIST 5) | unknown | no CI history in the repo; 14 days before 12-11 would need green from 11-27 | run CI daily on the candidate and record it | lead |
| No open Sev-1 or Sev-2 (SCOPE 5) | not met | no severity field in KNOWN-ISSUES. Candidates: KI-4044 (two disks from one image share an MBR id; boot could pick the wrong one), KI-4038 (Delete with nothing chosen removes the first vault secret), KI-105 (backup account name is only a claim) | owner sets severities; fix or list each | lead; owner |
| Class B rows verified on the listed machines, evidence in a beta gate file (SCOPE 2, CHECKLIST 2) | not met | no beta gate file exists; earlier evidence: Mac mini 2018, MacBook Pro 16,2, MacBook Pro 14,1, HP and Lenovo on older images (docs/HARDWARE.md) | one gate file: row, date, build, machine, result | hardware run |
| Class C resolved or waived in writing (SCOPE 3, CHECKLIST 3) | not met | 14 kind-1 decisions in `docs/project/BETA-RETRIAGE-C.md`; no waiver written in the repo | owner answers and signs waivers | owner |
| Clean install from released files, 24 h soak per machine (SCOPE 7, CHECKLIST 6) | not met | no soak run recorded anywhere | 24 h soak on each machine | hardware run |
| Signed files, licence file, SBOM from the tag (SCOPE 8, CHECKLIST 7) | not met | licence check failing in the last recorded run; SBOM not regenerated | regenerate and sign from the tag | lead |
| Boot budgets, no flicker on the Mac mini (CHECKLIST 9) | not met | no budget written; GRUB waits 20 to 30 s on the Mac mini (KI-008, UNPROVEN) | write the budget, measure it | lead; hardware run |
| Wi-Fi on the Mac mini, Bluetooth working or waived (CHECKLIST 10) | unknown | F-NET-11 partial (Impl 100, Test 50); BETA-RETRIAGE recommends labelling internal Bluetooth unsupported on this Mac; Mac mini 2018 Wi-Fi association not recorded in the repo | owner waiver for Bluetooth; Wi-Fi check on the machine | owner; hardware run |
| Test health: zero warnings, whole workspace green (CHECKLIST 12) | unknown | warnings gate exists (`./run.sh warnings`); last recorded full run is from October | run on the candidate | lead |
| Upgrade: old settings load, `--update` keeps data, migration wizard (CHECKLIST 11) | not met | no alpha fixtures or compatibility test in the repo | fixtures and a compatibility test | lead |

## 4. Owner decisions still open

Only the owner can close these. "Recommend" is the lead's reading of `BETA-RETRIAGE-C.md`.

| ID | Question | State | Recommendation | Who |
|---|---|---|---|---|
| F-NET-11 | Mac mini 2018 internal Bluetooth (BCM4364 needs a patch file macOS does not contain) | partial 100/50 | accept the limit, label unsupported, recommend a USB adapter | owner (waiver) |
| F-APPSTORE-02 | Official store root key not generated; `official-roots.txt` empty | partial 100/70 | generate and pin before release; Community and Trusted only until then | owner |
| F-APPSTORE-14 | Key custody, catalog location, reviewer rules | partial 100/50 | portal hosting, key on two offline copies, owner reviews first publishers | owner |
| F-AI-02 | Live OpenAI, Claude, Gemini checks need keys | partial 100/30 | supply keys, or waive as "verified on date X" | owner |
| F-VOICE-09 | Indic neural voices | deprecated in FEATURES.md, still class C in BETA-SCOPE | confirm deprecated; drop from the list | owner |
| F-BOOT-09 | Apple Silicon bare metal | deprecated 2026-10-27 (out of 1.0.0) | write the waiver the criteria ask for | owner |
| F-DRIVERS-10 | Mac mini 2014 Wi-Fi (self-built wl pack) | class C | waive (HARDWARE-MATRIX W11) | owner |
| F-QA-06 | 38 REVIEW licence rows | class C | pin, mark unverified, or remove each | owner |
| F-QA-11, F-QA-12, F-QA-13 | Signing key, downloads repository, Amazon key fingerprint | class C | make the key offline, outside the repo | owner |
| F-CORE-07 | Five questions in CORE-CONTRACT.md (relay, consent, expiry) | class C | answer them; major 1 after beta | owner |
| F-TCFG-06, F-WEBDEV-10, F-VPN-08, F-K3S-29 | Shared keys, web device default, rule precedence, Gitea ports | class C | per-person keys only; deny by default; deny beats allow; ports closed by default | owner |
| GitHub switch | Primary repository | G8 | after the history audit, on the candidate | owner |
| Beta name and gates | "0.1.0-beta.1" (assumed) and the draft BETA-GOAL gates | D-BETA-1 | confirm the name and the gate wording | owner |

## 5. Open bugs by area

BUG entries in KNOWN-ISSUES.md: 113 (of them 24 are marked "fixed in code, not yet seen on a device"; KI-852 and KI-729 are closed in code but still listed). UNPROVEN entries: 272. LIMIT entries: 192 (counted by entry lines, the header still says BUG 1).

* **Assistant, AI IDE, Git, chat (about 30):** KI-1103 to 1106, KI-3901 to 3921, KI-3935, KI-4002, KI-4130. Several are fixed in code, not yet on a device (KI-3907, 3908, 3909, 3910).
* **Settings and dialogs (UI SDK) (about 25):** KI-015, 641, 1055, 1060, 1062, 1064, 1065, 1066, 1073, 1075, 1090, 1401, 3960, 3961, 3999, 4000, 4038, 4039, 4040, 4043, 4065.
* **Browser and media (about 6):** KI-020, 714, 747, 5482, 5820, 5880, 4911 (seven tests timing out).
* **Hardware and drivers, Intel and Apple (about 14):** KI-073, 075, 077, 992, 1013, 1045, 1046, 1050, 1051, 4031, 4044, 4046, 5861, 4230.
* **Raspberry Pi 5, KV260 and ARM (about 13; not beta requirements per BETA-GOAL):** KI-1030 to 1039, 1041, 1048, 1049, 3939.
* **Dev tools, core, kube, fleet and tests (about 25):** KI-995 to 998, 1068, 1097, 1098, 1520, 1601, 1701, 2060, 3975, 4062, 4065, 4071, 4320, 5250, 5920.
* **Security and data safety (note these first):** KI-105 (backup account name is a claim), KI-4038 (destructive Delete defaults to the first secret), KI-3999 and KI-4000 (Delete with no confirmation), KI-4044 (boot disk choice).

The group counts are approximate; the IDs are exact.

## 6. Numbers against the targets

| Measure | Now | Target | Source | Status |
|---|---|---|---|---|
| All rows Impl | 97.6% | 100% (beta gate 1) | BETA-GOAL | not met; 71.8 row-equivalents short |
| All rows Impl, Sunday | 97.6% | 96% | SUNDAY-TARGETS-2026-12-06.md | met |
| All rows Impl, stretch | 97.6% | 99.7% | SUNDAY-TARGETS (lead's stretch) | not met (allows 8.8) |
| All rows Test | 61.5% | 75% (beta gate 2) | BETA-GOAL | not met |
| All rows Test, stretch | 61.5% | 80% | SUNDAY-TARGETS | not met |
| Apps Test | 52.0% | 70% | SUNDAY-TARGETS | not met |
| Core Test | 70.5% | 100% (core and SDK tests) | owner 2026-12-02 | not met |

## 7. What the Friday 2026-12-11 cut can honestly claim

It can claim: the alpha.15 line built and gated for the rows it names; the measured Impl and Test numbers above; the known-issues list with its 113 BUG entries; the hardware runs that exist, each with its build and machine; the written owner decisions.

It cannot claim: Impl 100, Test 75, a green candidate gate, a hardware run of the candidate on all four machines, an upgrade or rollback proof, a 14-day CI record, no open Sev-1 or Sev-2, a signed SBOM from a tag, or a public GitHub primary repository. Each of those is "not met" or "unknown" above.

## 8. Recommendation

1. Cut Friday as **0.1.0-rc.1** (release candidate) with the unmet criteria listed in the release notes. This is the honest wording for what is measured.
2. Keep **v1.0.0 on 2027-01-01** as the goal, decided then against G1 to G8 on the exact commit. The gap is 71.8 Impl row-equivalents and 13.5 points of Test, plus the hardware and upgrade work.
3. **Fallback, if the owner wants "beta" on 12-11:** D-BETA-1 allows a beta with the unmet items listed. Then the owner must first write the waivers (F-NET-11, F-BOOT-09, F-DRIVERS-10, rollback deferral), confirm the gate wording, and accept that the release notes list the unmet criteria. Without those, the label is not supported by the repository.
4. Before the cut, in this order: full gate on the candidate commit (G3); candidate image on the Mac mini 2018 and Lenovo (G4, the two machines the owner can reach fastest); KNOWN-ISSUES header and Sev labels (G7, Sev-1/2 list); SBOM and licence regeneration (G6).

No new features before the cut, as D-BETA-1 says.

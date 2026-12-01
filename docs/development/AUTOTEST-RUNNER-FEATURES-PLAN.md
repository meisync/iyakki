# Autotest runner features that unlock the Test backlog (plan, written 2026-11-25)

**For:** the lanes that work on `dist/autotest` and the owner who sets the Test target. **You will get:** the four things the autotest runner cannot do today, how many backlog rows each one would unlock, and a rough cost. Nothing here is built.

**Why.** The scenario backlog triage (`docs/development/scenario-backlog/README.md`) read 351 rows at Test 50 that need no person and have no scenario: no row can be proved whole by one scenario today, 282 are class C (a screen or a scratch QEMU guest cannot show their clauses). Most of the C rows wait for one of the four runner features below. The Test average rises only when an existing row rises, so these features are the way to move it past about 67 percent.

## 1. The `net` profile: loopback fakes the guest can talk to (F-QA-19)

A host-side profile that starts small fake servers on loopback and forwards them into the QEMU guest: an OpenAI-style model server (a scripted chat answer, a models list, an embeddings answer), a Git host (smart HTTP, a few repositories), a container registry, an HTTP host with a few pages and a `/metrics` page, and a Matrix-style homeserver answer for the messaging rows. `expect-http` stops being skipped on QEMU because the runner hands over a forwarded web port.

Unlocks (from the triage, about): the model and chat-tool rows (F-ROUTER-04, 09, 13, F-RAG-09, 14, 15, 16, 18, F-MODELHOST-05, F-MODELPICK-01 and 02, F-MSG-02 and 04, F-NVIDIA-01 and 02, F-PDF-06, F-LAB-02 and 03, F-MEDIA-04 and similar: about 25 rows), the fake-service rows named in AUTOTEST.md (F-APPSTORE-08, F-LINAPP-03 and 04), the web service rows that need `/metrics` (F-WEBSVC-10, 13), and most F-BROW rows that need a served page (about 20). Cost: the fake model and the HTTP host exist in pieces in the repository's tests (`iyakki-testkit`, the loopback fakes of the agent tests); a runner profile that starts them and a verb to reach them is about two to three days.

## 2. A seeded guest: start with data already in it (F-QA-20)

A clean scratch guest cannot open DASH, FLOWS or the AI IDE with something in them. The runner needs a way to seed the scratch account before the scenario starts: a dashboard, a flow with a run, a workspace with a board and a Git repository, a store catalogue, an installed item, an account with a second user. Done through the same `dev` interface the scenarios already use (the seed is a list of `dev` calls and file pushes written in the scenario header: `seed: ...`), so no new privileged path is added.

Unlocks about 20 rows (the DASH and FLOWS rows, the IDE tab rows F-IDE-02, 05, 13, 14, 17, the Git tab rows F-GIT-10, 14, 16, the Store catalogue rows). Cost: about two days, mostly the header verbs and the seeds' fixtures.

## 3. A fake cluster in the guest (F-QA-21)

About 25 rows need a cluster, a namespace or a sandbox (F-K8S-02, 06, 08, 10, 15, 26, 27, 31, F-K3S-29 and 30, F-INST-20, 23 and 24, F-LINAPP-08, 12, 14, 16, F-SBX-03 and 05, F-JOBS-04). Two routes: a real k3s inside the QEMU guest (to be checked: whether the image carries the k3s binary and how much memory and boot time a scratch guest needs; the figures here are guesses), or a stub API server that answers the `kubectl` calls the product makes. The real k3s is more honest and also proves the product against the thing it manages; the stub is faster and smaller. Recommendation: the real k3s in one guest profile (`cluster`), the stub only for error cases.

Cost: about three days, plus a QEMU run that is slower than today's.

## 4. Smaller runner gaps from AUTOTEST.md and the triage

* A `real` scenario cannot use `expect-sh` (F-BOOT-33 waits for it); the machine path passes no `sh`.
* One suite call per distinct `run_pages.py --only` command line would save about 40 minutes of browser runs.
* The AI IDE and the Store hide cards (firmware items) unless the machine reports missing firmware: a fake `missing firmware` fact the runner can set would unlock F-DRIVERS-50, 51, 53 and F-SETUP-17.
* A QEMU monitor step (`device_del`) would turn F-LOSS-03 (drive loss mid-session) from class C into B.
* A release-profile image (`IYAKKI_IMAGE_PROFILE=release`) for F-REL-09.

## Order and expected gain

1. The `net` profile (about 45 rows), then the seeded guest (about 20), then the fake cluster (about 25), then the small ones (about 10).
2. Each unlocked row still needs a scenario that covers every clause with an empty `not-covered`, so many become a visible sub-row first; the sub-row rises, the parent keeps its API clauses. The average moves only for rows that already exist. A rough estimate: about 100 rows reachable at +20, that is about +1 point, so these four features together bring the Test average from about 67 to about 68 percent, not to 70. The rest of the way is the real-machine evidence (the Manual: needed rows) and the rows that need a person.

Therefore: 70 percent is not a test-writing target; it is a mix of these features, a hardware campaign and a review of which rows can honestly be raised. This plan lists the features; the owner decides the order.

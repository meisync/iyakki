# Manual run log, lane hpSDK, 2026-12-18

Machine: the HP test machine (ELAN2513 touch screen, 1920x1200), live UI program built on its own k3s builder and pushed twice. All finger input was injected with the dev tool; the touch panel counted 0 events in `dev touch probe`, so no real finger was proven. Model: text only.

## Raised
- F-SDK-443 Test 50 to 70: slider by mouse and injected finger, stepper, switch (see KI-42700).
- F-SDK-8995 Test 50 to 70: Chat selection by drag, long press, double and triple click.

## Fixed in code (test first)
- Slider tracks are pointer regions; a finger on a track sends pointer events; Settings shifts pointer y by the page title row (KI-42700).
- Board graph: a sideways wheel step pans the graph (KI-42401, part).

## Noted without a raise
- F-SDK-3101 (wheel fix, pinch and hover still open), F-SDK-326 (RUNS history is not the selectable variant).

## Not run
- F-SDK-624c rich answer selection: the model timed out twice ("model kept thinking for 120 s") while the HP was building.
- LEARN rows: no study plan could be made for the same reason.
- Rows 7442, 8623, 2481, 26, PDF 998 and 3601: need a held real finger or were not reached in time.
- Skipped for a person's hands: vault cards, vendor logins, microphone switch, third-party installs.

## Open
- KI-42701 slider writes stall the screen 0.5 to 1.5 s; KI-42702 other Settings pages untried.

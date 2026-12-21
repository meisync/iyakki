# Studio: screen recording, screen marker, movie editor, agent tools, photo frame (queued 2026-12-19, PARKED)

Owner request: screen recording; movie video creation and agent tools with transitions, animation and the usual compose and cut features; a screen marker; a photo frame that takes an image folder and shows pictures one by one or several at once with different effects.

Rows F-STUDIO-01 to F-STUDIO-07 (all planned, parked, left out of the percentages; delete a row's line in parked-rows.txt when work starts).

## Order when it starts
1. F-STUDIO-07 photo frame (smallest; builds on the screen saver slideshow F-SCRN-05, folder reads through the core).
2. F-STUDIO-02 screen marker (an overlay layer in the shell; the agent pointer tool).
3. F-STUDIO-01 screen recording (core capture facet with a consent card; frames to a file).
4. F-STUDIO-03/04 editor and effects (pure functions over frames, tested on golden frames).
5. F-STUDIO-05 export (needs the AV add-on built on the device on the person's click; nothing hosted or shipped) and F-STUDIO-06 agent tools last.

## Rules that apply
Everything through the core; consent card for screen and sound capture; no third-party codec shipped; tests first (golden frames for effects); chat tool for every switch with approvals; touch and sweep stay frozen (the SDK adopts them).

## Added 2026-12-19: movie tools for chat and every model
Owner: the movie editing and creation tools must be available in chat so Claude or other models can make a tutorial video, review and edit an existing video, add a voice-over and so on.
- F-STUDIO-06 the tools themselves; F-STUDIO-08 they are in the tool list of every chat model and of external agents through the bridge (one shared tool module, same approvals).
- F-STUDIO-09 review an existing video (frames to the vision model, sound to speech-to-text, timestamps, proposed edits the person accepts one by one).
- F-STUDIO-10 voice-over (narration to its own track, fitted to scenes, ducking, captions).
- F-STUDIO-11 tutorial video from a screen recording (click events become steps, auto zoom, marker, captions, voice-over).
Order: tools and the editor core first (03, 06, 08), then voice-over (10) and review (09), then recording based tutorials (01, 02, 11).

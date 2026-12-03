# Core-owned audio: speech and playback for a connection (design note; DECIDED 2026-12-01, see the end; first slice being built)

Written 2026-11-30 for the lead. Status: DESIGN ONLY. No code follows from this file yet. It is the "core must own audio first" the golden list of
`crates/iyakki-ui-rpc/tests/agent_facets_quiet.rs` names as the reason three methods of `HelpersB7` stay quiet (KI-1097).

## The problem

The screen program `iyakki-ui` reaches the core over a socket and must never start a process, hold a device or name a program. Three accessors break that:

* `command_sink(play_cmd)`: the screen names the play command (a program) and gets a `Sink` that runs it (`story_port.rs`, `learn_port.rs`, `chat.rs`).
* `system_players()` and `system_recorders()`: a live speaker and a live microphone of the machine (`iyakki-apps/src/lib.rs`).

`tts_status`, `tts_status_text` and `quick_engines` are already served (`served_helpers_b7.rs`); they only read. The rest of this note is what the core would own.

## Principle

The core opens every audio device, picks every program (play command, recorder, engine) from its own saved settings and the account's policy, and tells the
screen only words and short status. The screen holds no `Sink`, no `Recorders`, no `Players` and no program name. What the person hears is decided by the core.

## Objects (all per connection, bound to the account of the connection through `acting(reg)`)

**`CorePlayback`** (root call `core_playback`). The screen feeds it WORDS and it speaks them on the core's speaker.
* `speak(text, voice_word, speed, lang) -> id`: the core makes the sound with its own engine of Settings -> Voice (`reading_synth`) and plays it through the play
  command it holds. Text is at most 64 KiB per call, a voice word is a name (never a path), speed is clamped to 0.5..2.0, lang is a short tag.
* `say_status(id) -> [state, chunk]` (`playing`, `paused`, `done`, `failed`, and the words of why); `pause`, `resume`, `stop`, `seek(chunk)`.
* One playback per connection at a time; a new `speak` stops the old one. The object is released when the connection ends or the person signs out, and the sound stops with it.
* Priority and the card: the core uses the mixer when it runs (`audiosink::open_output`), so a story, a radio and a lesson do not fight for the card (AUDIO-MIXER.md).
* The play command comes from the core's settings only. `command_sink` stays quiet for good; the screen never sends `play_cmd`.

**`CoreRecording`** (root call `core_recording`). The screen asks; the person approves on the core's card; the core records.
* `start(purpose_word) -> id` is refused unless ALL hold: the account's `voice` policy is on, the microphone is not muted, Settings -> Voice allows it, and the person
  answered the approval card (below) for this purpose in this session. Purposes: `dictation`, `assistant`.
* `level(id) -> number 0..1` and `state(id)`; `stop(id) -> text` returns the TRANSCRIPT as words (the core runs speech to text itself), never the recording.
* The microphone sign and the mute stay the core's; the sign is on while the object records.
* `system_recorders` stays quiet for good: the screen never gets a `Recorders` object.

## What crosses the socket

Words (text, a voice name, a purpose), numbers (speed, level, chunk), and short status words. Never raw audio.
The repository has byte objects (`Download` and `Upload` in `served_hosts.rs`) but no audio stream object; this design does not use them, so nothing here
needs a new kind of transport. The browser voice and the voice helper page (`HostVoice`, `ToClient`/`FromClient`) are the exception that already exists: the
SCREEN speaks with its own browser engine, and the core only receives the screen's words about itself (kind of screen, can it speak), which `tts_status` carries.
Sound to a remote device (a cloud tenant) is a different path (CLOUD-AUDIO-STREAMING.md) and is not touched.

## How `StoryReader` would be served

`StoryReader::start(chunks, from, open, voice_key, synth, sink)` takes a `Synth` and a `Sink`: two live objects the screen builds from `reading_synth` and
`command_sink`. They cannot cross the socket. Instead a core object `CoreStoryReader` (root call `core_story_reader`, replacing `StoryFacet::new_reader`)
would take the pieces and the CHOICE in words: `start(chunks, from, open, voice_word, speed, lang)`. The core builds the synth from its settings and the sink from
its own play command (or the browser sink when the engine is the browser voice: then the core relays each piece's text to the screen and the screen speaks it).
`append`, `close_input`, `pause`, `resume`, `stop`, `seek`, `set_speed`, `set_words`, `is_active`, `status`, `snapshot`, `now_ms` and `level` are served as plain calls; `snapshot`
holds numbers and a status word and is cached for one frame in the program (the page asks on every frame). `sounds()` returns audio and is NOT served (the
page that wants the sound to save asks the core for a file through the existing byte objects, on its own call). `set_time_source` is test only and stays local.
A chunk is `[unit, start, end, text]` (it already serializes); the whole list is bounded (at most 4000 chunks, 1 MiB of text).

## The audit line

One line per start and per stop, in the core's audit, holding NAMES only: the account, the object (`playback`, `recording`, `story_reader`), the engine id
(`espeak-ng`, `http`, `browser`), the purpose word and the outcome (`ok`, `refused`, `failed`). Never the text spoken, the transcript, a file path, a key or a server address
(the host of a speech server may be named only as the existing `speech_server_of` words do).

## Failure and consent rules

* Nobody signed in: refused in words, no device is touched. A guest or an account with `voice` off: `NotAllowed` in words.
* Every failure is a sentence the page shows (no engine, no player, device busy, mute on, approval refused); a failed call never becomes silence.
* Approval card for recording: asked by the core on the shell the person sits at, answered by tap or key, never by voice, never by the screen program's own
  decision, asked again each session and each purpose. A remembered answer is not kept across a restart. Mute stops a recording at once.
* The core refuses to play when the account's policy forbids voice, when the speaker is held by a player the person has not agreed to stop (the existing sound
  holder dialog), or when more than one playback would run for one connection.
* Limits: text per call, calls per second (the core answers `slow down` in words), one microphone user at a time machine-wide.

## NOT decided (questions for the lead)

1. Whether `CorePlayback` and `CoreStoryReader` are one object or two. TALES, the lesson reader and the chat answer reader share the reader today; merging is simpler, splitting keeps the lesson page small.
2. How the screen gets word-by-word highlight (`snapshot.word`) without audio: the core's clock or the screen's, and whether the highlight may lag by one frame.
3. Where the speech-to-text of a recording runs for a cloud tenant (the person's device or the machine): depends on CLOUD-AUDIO-STREAMING.md and is left open.
4. Whether a second signed-in account on the same machine may record while the first plays (one speaker, one microphone, two connections).
5. Whether the approval card for recording is per session or per purpose and time; this note says both, the owner may want less asking for the dictation tile.
6. The browser voice relay: a screen in a remote browser speaks by itself, so the core sends pieces as text; no design for a lost screen mid-story (the page's current rule is to fail the piece).
7. Whether `quick_engines` should return only the engines the page uses (the page keeps the HTTP ones) so the core's program paths never reach the screen.
8. Owner decision needed before code: this changes who opens the sound device; it should wait for the owner's yes, like the other security-sensitive objects in IDE-HANDOFF-SPLIT.md.

## DECIDED 2026-12-01 (the lead, under the owner's delegation, after the owner's yes of the same day: "speech and playback can be part of SDK and core")

1. **Two objects**: `CorePlayback` (play, pause, stop, volume, the sink) and `CoreStoryReader` (the reader of TALES, the lesson reader and the chat answer reader, built on `CorePlayback` inside the core). Splitting keeps the lesson page small.
2. **Word highlight** comes from the core's clock: `snapshot.word` is the index the core is at; the screen draws it and may lag by one frame.
3. **Cloud tenant speech-to-text**: not in this slice. On a machine the recognition runs on the machine; for a client that negotiated `client.microphone` it may run on the client later (CLOUD-AUDIO-STREAMING.md); left open there.
4. **A second signed-in account**: one speaker and one microphone. A request while another account holds the microphone or the speaker is refused in words ("another account is using the microphone"); the account that holds the machine's display session has the speaker.
5. **Approval card for recording**: per session for the dictation tile (one card, kept until the session ends), per purpose and time for any other recording; every start is audited by names.
6. **Browser voice relay**: unchanged in this slice (a lost screen mid-story fails the piece, the page's current rule).
7. **`quick_engines`** returns only the engines the page uses (the HTTP ones); a program path never reaches the screen.
8. **Owner yes**: given (2026-12-01). The security rules stay: the screen sends words only, the core opens the device, the person's card for the microphone, the audit line of names.

## BUILT 2026-12-02 (lane K4, F-SDK-6710, 6729, 6731)

`crates/iyakki-ui-rpc/src/served_audio.rs` serves the three objects as root calls `core_playback`, `core_story_reader` and `core_recording` (one object each per connection, `AudioOf` in `ServedParts`, wired by `iyakki-compose` with the core's own voice settings, play command, recorders and story reader over ONE gate for the machine). Decisions taken while building (the design was silent):
* `CorePlayback` is a one-piece reading on the same reader as `CoreStoryReader`, so pause, resume, stop and the sound holder dialog (`announce_holder`) come for free.
* The program's reader (`RemoteStoryReader`, wired as `story()` of the facade) sends the voice, speed and language its synth carries (`Synth::choice`) as words; its own synth and sink are dropped and the core builds its own from its saved settings.
* The microphone card is reported by the screen (`approve(purpose)`, the ticket pattern: audited, bounded, kept only in the object, never over a restart): `dictation` for the session, `assistant` for ten minutes, any other purpose refused. `start` without it is refused in words; a mute ends a recording at once and keeps nothing.
* Stricter choices: the browser voice is the screen's own (the core says so); a second account is refused while the first holds the speaker or the microphone, the same account takes it over; text 64 KiB, 4000 pieces and 1 MiB per reading, also after `append`.
* `system_players`, `system_recorders` and `command_sink` stay quiet for good (raw sound never crosses the socket); their reasons in `agent_facets_quiet.rs` now name the built replacements.
* NOT proven: a real sound card and a real microphone (Manual needed); the pages still call `command_sink` and the `Recorders`, they move to these objects page by page.

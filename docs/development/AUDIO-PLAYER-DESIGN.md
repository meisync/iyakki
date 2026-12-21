# The permanent audio player (design, 2026-12-20)

Owner decision 2026-12-20: sound plays in the background from one permanent, high-quality player inside the core, not through `aplay` processes fed from a busy thread. This note says what exists, what was found, what the player is, and the stages. It builds on [`AUDIO-MIXER.md`](AUDIO-MIXER.md) (the mixer written in October) and follows [`NEVER-BLOCK-THE-UI.md`](NEVER-BLOCK-THE-UI.md).

## What plays sound today

Everything goes through one door, `crates/iyakki-agent/src/audiosink.rs` (`open_output`, `play_wav`), inside the core process (the agent's services run in process 1):

| Who | How |
|---|---|
| Radio (`radio.rs`, thread `iyakki-radio`) | decodes MP3 in-house (or reads the decoder helper's pipe) and writes each decoded frame |
| Media player (`player.rs`) | `ffmpeg` add-on as decoder, 48 kHz stereo PCM |
| Speech, read aloud, Kokoro (`voice.rs`, `audiosink_stream.rs`) | WAV per sentence, brought to 16-bit and 48 kHz |
| Cues and notification sounds (`syssounds.rs`) | short WAVs |
| The browser's remote sound (`webmix.rs`) | a mixer source when Web mix is on |
| Bluetooth A2DP (`btsound.rs`, `btaac.rs`) | its own output device through the same selector (`audioout.rs`) |

With `sound.mixer` on (the default since 2026-10-28; the head of `AUDIO-MIXER.md` still says off) sources write into rings and one mixer thread (`iyakki-mixer`, asks for real-time priority 10) feeds ONE `aplay` through a pipe, paced by a clock model with a 300 ms lead: that is the `aplay` the System app showed on the Lenovo. With the mixer off every sound is its own `aplay -D iyakki` child and the writer does a blocking `write_all` on its pipe: one program at a time.

## What was found (code reading; the Lenovo was not touched)

The report: Radio playing on the Lenovo, `aplay` running, process 1 at 97 % of one core, animations stutter.

1. No loop in the audio feed spins. The pipe writes block; the mixer thread naps 50 to 250 ms when it has nothing to do. The thread that burns the core is not named by the audio code: the per-thread numbers of process 1 (lane `next/idle-io`) are needed to name it.
2. `radio.rs emit()` computed the 28 bars on the decode-and-write thread for every frame: a `cos()` per sample per band (about 1.2 million a second), a buffer allocated per frame, then a mutex that the UI also took. Fixed (stage a).
3. The Radio screen read its player eight times per heartbeat and per event on the thread that draws; each read took the handle, called and gave it back: about 24 round trips to process 1, and the add-on question walked the program folders with `stat` each time. Fixed (stage a2).
4. A blocked or busy core shows as lag on the screen long before it shows as load: the heartbeat waited for each of those answers.

## The player

One long-lived engine in the core, started once, the only owner of the output device:

```
sources (radio, media, speech, cue, alarm, browser)        readers (Radio bars, dial, Settings)
   | write_i16_wait: blocks when its ring is full              ^ atomics only
   v                                                           |
 ring per source  ->  mix thread  ->  level tap (copy)  ->  analyser thread (25 looks a second)
                        |  resample (windowed sinc), channel map, per-source gain, ducking,
                        |  master gain and mute, soft saturation, float inside
                        v
                     device sink: the kernel PCM, opened once, BLOCKING write of one period
                        |  (no pacing sleep, no polling; the card's clock is the clock)
                        v  falls back to one `aplay` when the device cannot be opened (logged)
```

* **Mix thread** (`mixer/mod.rs`, exists): 48 kHz, 20 ms periods, f32 inside, buffers allocated at start. With a device sink that paces (`Sink::paces()`), the thread does not sleep on a clock model: the blocking period write is its only wait, so the wake-ups per second equal the periods per second (50) and no more.
* **Sources** (exists): a ring per source (6 s radio and media, 2 s speech, 0.5 s others), jitter levels, fade on underrun, underruns counted per kind.
* **Resampler** (exists, `mixer/resample.rs`): in-house windowed sinc, 16 zero crossings, tabulated.
* **Device sink** (`mixer/pcm.rs`, new): opens `/dev/snd/pcmC<card>D<dev>p` itself and sets the hardware parameters with the kernel's own calls. No library is linked (the image's ALSA library is LGPL and only `aplay` uses it). The software plugins of that library (`plug`, `softvol`) are therefore not in the path; the sink does their work: it picks the format the card offers (S16_LE, then S32_LE, then S24_LE in a 32-bit word, then packed S24_3LE), fans stereo out to the card's channel count, and the mixer's master gain carries the volume and mute of Settings -> Sound (`Selector::prefs_gain`).
* **Quirks kept**: the Apple CS8409 codec offers S24_LE and S32_LE; S24_LE as the library's `plug` picked it was 48 dB quiet. The sink prefers S32_LE (sample in the top bits) and, for a card with only S24_LE, writes the sample in the low 24 bits at full scale. T2 Macs (fixed 4 channels, fixed periods): stereo is fanned to all four as `softvol::fan_route` does. A card that takes neither 48 kHz nor one of the formats is left to the `aplay` fallback.
* **Underrun**: the write answers `EPIPE`; the sink prepares the device again, counts it (`xruns`, shown in the mixer's status line) and goes on. Never a retry loop without a wait.
* **Hot-plug and output change**: the sink remembers the selector's generation (`audioout::output_state().generation()`); the mixer already closes and reopens a stale sink, the sources keep their rings.
* **Bluetooth and the default device**: unchanged, through the selector. A device name that is not a kernel card (`bluealsa`, a sound server) goes to the fallback.
* **Level tap** (`leveltap.rs`, new): the playing thread copies a mono fold into a preallocated ring of atomics; `iyakki-levels` computes the peak and the bands 25 times a second with tabulated coefficients and parks when nothing plays; readers load atomics. Nothing a reader does can hold the audio path.
* **Control**: the existing sound facet and chat tools; the same volume and mute state. The UI program never opens a sound device. The switch is `sound_player_engine` (status is free, set asks) and one line in Settings -> Sound: "Player: built-in (new) / aplay (old)".
* **Fallback**: `aplay` stays. Engine off, or the device cannot be opened by the sink: the old path, with a log line that says why.

## Stages

| Stage | What | State |
|---|---|---|
| a | level tap off the audio thread; readers on atomics | built, tests |
| a2 | Radio: one snapshot call, handle kept, background reader, add-on answer remembered | built, tests |
| b | device sink with blocking period writes under the mixer; pacing by the device; fake device for tests | see the lane report |
| c | switch (setting, Settings line, chat tool), default OFF until a real card has played | see the lane report |
| later | 24-bit float path to the card, per-device latency measured not modelled, capture side, the T2 run | not started |

## Tests

Fake device (`FakePcm`: an in-memory ring that records frames, refuses formats on request, answers an underrun on request) and the mixer's manual clock: deterministic, no sleeps. Ten seconds of playback: 500 period writes, 500 wake-ups of the mix thread, 250 looks of the analyser whatever the decoder's frame rate.

## Not measured

No device was touched. CPU numbers in the lane report are from the build host with the fake device unless they say QEMU.

Measured 2026-12-20:

- QEMU on the build PC (KVM, the real kernel, an emulated Intel HDA card, a device-profile core, `dist/qemu/sound-player-test.sh`, 60 s of a
  44.1 kHz tone resampled to 48 kHz): mixer thread 1.46 percent of one core (mixing itself 1.25), whole core process 1.75 percent, 3000
  periods, 3001 wake-ups, 0 pacing sleeps, 0 underruns; the emulator's sound file holds the tone (440.0 Hz, peak as sent).
- A Mac build host, debug build, fake card on the real clock, 53.8 s: mixer thread 29 percent of one core (unoptimised resampler), 2713
  periods, 2714 wake-ups, 0 pacing sleeps. The bars: 0.98 percent of a core on the play thread before, 0.08 percent on the play thread plus
  0.50 percent on the analyser thread now.
- No real sound card yet, and not from a session (KI-51101).

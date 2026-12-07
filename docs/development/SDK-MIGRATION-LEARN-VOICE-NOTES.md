# LEARN lessons, VOICE Dictate and PDF selection on the UI SDK: notes (2026-11-30)

Rows: F-SDK-998 (PDF selection), F-SDK-1041 (LEARN lessons), F-SDK-1042 (parity), F-SDK-1051 (VOICE Dictate); what was split off: F-SDK-3600 to F-SDK-3607.

## What was built, where

| Piece | SDK port (in-memory fake) | App | Shell adapter |
|---|---|---|---|
| PDF selection | `iyakki_ui_sdk::pdftext` (`PdfChar`, `PageSelect`), `PdfPort::chars`, `PdfEvent::Chars` (`MemPdf`) | `iyakki-app-pdf` | `apps/pdf_sdk.rs` (`Job::Chars`, `chars_in_picture_space`) |
| LEARN lessons | `iyakki_ui_sdk::lesson` (`LessonPort`, `MemLessons`) | `iyakki-app-learn` (`lessonpage.rs`, `LearnApp::with_lessons`) | `apps/learn_lesson_sdk.rs` (`CoreLessonPort`) |
| VOICE Dictate | `iyakki_ui_sdk::dictate` (`DictatePort`, `MemDictate`) | `iyakki-app-voice` (`dictatepage.rs`, `VoiceApp::with_dictate`) | `apps/voice_dictate_sdk.rs` (`CoreDictatePort`) |
| VOICE Dictate Assistant pane (F-SDK-3607) | `DictatePort::assistant`, `revise_consent`, `revise` (`ReviseKind`, `Proposal`; `MemDictate`) | `dictatepage.rs` (Shorter, Formal, Translate, Ask the assistant, Apply, Discard, Undo, Show original, Read back) | `CoreDictatePort::revise` over the speech kit's revision worker |
| VOICE recorder (F-SDK-3605) | `iyakki_ui_sdk::recorder` (`RecorderPort`, `MemRecorder`) | `iyakki-app-voice` (`recpage.rs`, `VoiceApp::with_recorder`) | `apps/voice_rec_sdk.rs` (`CoreRecorderPort`) |
| PDF forms and Save copy (F-SDK-3600) | `PdfPort::fields`, `save_copy` (`PdfField`, `PdfEvent::Fields`, `Saved`; `MemPdf`) | `iyakki-app-pdf` (Form fields list, Save copy card) | `apps/pdf_sdk.rs` (`Job::Fields`, `Job::Fill`, `write_copy`) |

Each new port is optional on its app (`with_lessons`, `with_dictate`): a host that gives none shows what it showed before, and the WASM tile of LEARN still builds as it did. The shell tiles `LearnTile` and `VoiceTile` give them.

## The rules that were kept

- A model is asked only when the person asks: opening a lesson page sends nothing; Write lesson, Simpler, Deeper, Write again (a yes first over a saved lesson) and Ask a question are the person's act, and the chat tools that do them ask. The model gets no tools.
- Dictate never records by itself. A speech engine or a corrector on a machine the person has not agreed to yet asks first with the SDK's consent card.
- The lesson file is the core's: a lesson written here is the file the older tile and the chat's study tools read.

## Differences from the older pages (open)

- LEARN lesson (written 2026-12-02, F-SDK-3602): a click on a section heading jumps to it, the lesson's words are selected with the pointer and copied (Ctrl+C), and a writing model on another machine asks first (the card; the port knows through the chat's model target). In the browser tile (F-SDK-6005, F-SDK-7704) saved lessons are read and the day ticked, and a lesson is written and a question answered through the web service with the chat model the person chose; a model on another machine is refused until it is agreed to once in the LEARN app on the computer (the consent card does not travel over the lesson wire yet), and the pictures are not drawn there (F-SDK-7705).
- Dictate: the Assistant pane, Show original and Read back are written (F-SDK-3607) and reach a real model through `CoreAssistPort` (F-SDK-7480). The changed words are marked in the proposal (F-SDK-7700) and one spoken instruction can be listened for (F-SDK-7701: it goes in the instruction line and is never sent by itself).
- Recorder (F-SDK-3605, shell port F-SDK-7481): the one microphone is shared with dictation by `MicLock` (a recording refuses while a dictation records and the other way round); the recordings are the files of the person's `Recordings` folder, named `recording-<time>` as before.
- My IYAKKI (F-SDK-3606, shell port F-SDK-7482): the worker's "did you say ..." question is shown as a card named "Did you say" whose Allow is yes; the older tile has a button pair for it. The wake phrase stays experimental and off by default and is not on this page.
- Parity tests (`tests/parity.rs` of iyakki-app-voice, iyakki-app-mesh, iyakki-app-inbox, iyakki-app-learn) list what is the same; what differs on purpose is in the words of the refusals (the SDK says "Your account does not include Voice.", the older tile "Voice is not enabled for your account."), the names of a recording, and the INBOX audit line of a delete (KI-3935: the older tile writes its sentence, the new app the title).
- PDF: the forms and Save copy (F-SDK-3600), pinch and swipe (F-SDK-3601).

## Not run

A real model, a real microphone and speech engine, the voice reading, a screen, the browser, a rotated real PDF. The committed `tile.wasm` files were not rebuilt (F-SDK-3603).

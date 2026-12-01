# LEARN lessons, VOICE Dictate and PDF selection on the UI SDK: notes (2026-11-30)

Rows: F-SDK-998 (PDF selection), F-SDK-1041 (LEARN lessons), F-SDK-1042 (parity), F-SDK-1051 (VOICE Dictate); what was split off: F-SDK-3600 to F-SDK-3607.

## What was built, where

| Piece | SDK port (in-memory fake) | App | Shell adapter |
|---|---|---|---|
| PDF selection | `iyakki_ui_sdk::pdftext` (`PdfChar`, `PageSelect`), `PdfPort::chars`, `PdfEvent::Chars` (`MemPdf`) | `iyakki-app-pdf` | `apps/pdf_sdk.rs` (`Job::Chars`, `chars_in_picture_space`) |
| LEARN lessons | `iyakki_ui_sdk::lesson` (`LessonPort`, `MemLessons`) | `iyakki-app-learn` (`lessonpage.rs`, `LearnApp::with_lessons`) | `apps/learn_lesson_sdk.rs` (`CoreLessonPort`) |
| VOICE Dictate | `iyakki_ui_sdk::dictate` (`DictatePort`, `MemDictate`) | `iyakki-app-voice` (`dictatepage.rs`, `VoiceApp::with_dictate`) | `apps/voice_dictate_sdk.rs` (`CoreDictatePort`) |

Each new port is optional on its app (`with_lessons`, `with_dictate`): a host that gives none shows what it showed before, and the WASM tile of LEARN still builds as it did. The shell tiles `LearnTile` and `VoiceTile` give them.

## The rules that were kept

- A model is asked only when the person asks: opening a lesson page sends nothing; Write lesson, Simpler, Deeper, Write again (a yes first over a saved lesson) and Ask a question are the person's act, and the chat tools that do them ask. The model gets no tools.
- Dictate never records by itself. A speech engine or a corrector on a machine the person has not agreed to yet asks first with the SDK's consent card.
- The lesson file is the core's: a lesson written here is the file the older tile and the chat's study tools read.

## Differences from the older pages (open)

- LEARN lesson: no click on a section heading to jump, no selecting text in the lesson, no notice when the chat's model is on another machine (F-SDK-3602). The write does not start by itself when a day without a lesson is opened (the older tile did): the person presses Write lesson.
- Dictate: no Assistant pane, no Show original, no Read back (F-SDK-3607); the recorder and My IYAKKI are not in this app (F-SDK-3605, F-SDK-3606).
- PDF: the forms and Save copy (F-SDK-3600), pinch and swipe (F-SDK-3601).

## Not run

A real model, a real microphone and speech engine, the voice reading, a screen, the browser, a rotated real PDF. The committed `tile.wasm` files were not rebuilt (F-SDK-3603).

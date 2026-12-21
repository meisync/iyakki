# RAG for files and folders (queued 2026-12-19)

Request: an option to **enable RAG** for a document, an image, or a folder of pictures. Microsoft Office files, PDF, pictures and text are converted to Markdown so the existing knowledge base (F-RAG-01, hybrid BM25 + vector) can vectorize them and search fast.

Rows: F-RAG-19 (the switch), F-RAG-20 (converters), F-RAG-21 (pictures and scans), F-RAG-22 (watch and speed), F-RAG-23 (settings, approvals, chat tools), F-RAG-24 (golden set).

## Design in short
- **Converter crate, in-house, permissive, no new dependency** (owner rule: build ourselves): ZIP reader + XML for docx/xlsx/pptx/odf, small RTF and HTML readers, a PDF text extractor (object streams, Flate, ToUnicode maps, reading order by position). Output is Markdown with a source map (path, page or slide) so every passage cites where it came from. Encrypted or image-only PDFs are reported, not guessed.
- **Pictures:** text for the index comes from the local vision model (caption plus visible text), cached by content hash; OCR fallback is a later row. Never any picture-generation call.
- **Pipeline:** enable -> scan -> convert -> chunk -> embed -> store in a collection `mine/files/<name>`; file events from the core keep it current; disable drops the passages. All file reads go through the core (everything-through-the-core rule), the folder is added by the person's click, one audit line each.
- **Speed:** only changed files are re-embedded; parallel conversion with a memory cap; target under 100 ms per search on 10,000 passages; progress and failures visible.
- **Chat tools:** `rag_enable`, `rag_disable`, `rag_status` (free), approvals on enable.

## Tests first (TDD)
Golden set of one file of each kind with questions; converter unit tests per format; real-core run; device run with the local model for pictures.

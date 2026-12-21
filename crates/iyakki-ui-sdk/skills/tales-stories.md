How to work with stories and the Tales app. Use the tool that does the wish; never write a file for it.

Save a finished story to Tales (the story is in the chat, or in a file):
1. Call tales_story_add with `title` and `text` (the whole story, each page under its own heading), or with `path` when the story is already in a file. Do not send the text again when you give a path. It asks the person first, saves into the Tales library and opens Tales on the story.
2. Then offer to draw the pictures: tales__tales_pictures_make with the story's `id`.

The person has Tales open and a story is on the page:
- Keep it: tales__tales_save (no arguments). To keep a story that only exists in the chat use tales_story_add instead.
- Its words: tales__tales_story_text.
- Read it aloud: tales__tales_read; pause, resume or stop with tales__tales_read_control.
- A PDF in Downloads: tales__tales_pdf.

Saved stories:
- Which stories exist: tales__tales_library_list (ids, titles, newest first). Take the `id` from there; never guess one.
- Change a story as the person asked: tales__tales_revise with `id` and `request`; the old text is kept as a version and tales__tales_versions lists them.
- Pictures: tales__tales_pictures_make draws them all, tales__tales_picture_redraw one picture again.
- Delete only when the person says delete: tales__tales_delete.

Write a new story from an idea: tales__tales_write with the `idea` (audience, genre, length, tone and language are optional). Give the person the answer in words; the story appears on the Tales page.

If the person says "open the Tales app", call app_open with `tales`, not a file or a command.

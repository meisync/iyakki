"""The golden review page (F-QA-16): the side-by-side pictures a run wrote for screens that differ from their golden, on one offline page.

Each picture is `golden | actual | changed pixels in red` (golden.write_diff_picture). The page carries them inline (data: addresses), so it opens from
a file with no server and no network. A person looks, then re-runs with --update-golden for the ones that are right. Nothing here changes a result.
"""
import base64
import html
import os

SUFFIX = "-golden-diff.png"


def scan(folder):
    """Every `STEP-golden-diff.png` under `folder`, as [{row, step, path}] sorted by row and step. The row is the folder the picture sits in."""
    found = []
    for root, _dirs, files in os.walk(folder):
        for name in files:
            if name.endswith(SUFFIX):
                found.append({"row": os.path.basename(root), "step": name[: -len(SUFFIX)], "path": os.path.join(root, name)})
    return sorted(found, key=lambda i: (i["row"], i["step"], i["path"]))


def render(items):
    esc = html.escape
    parts = ["<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Golden screens that differ</title>",
             "<style>body{font:14px sans-serif;margin:1.5em;background:#222;color:#eee}img{max-width:100%;border:1px solid #555}h2{font-size:15px}</style></head><body>",
             "<h1>Golden screens that differ</h1>", "<p>Each picture is golden | actual | changed pixels in red.</p>"]
    if not items:
        parts.append("<p>No screen differs from its golden in this run.</p>")
    for i in items:
        parts.append("<h2>%s, step %s</h2>" % (esc(i["row"]), esc(i["step"])))
        try:
            with open(i["path"], "rb") as f:
                data = base64.b64encode(f.read()).decode("ascii")
            parts.append("<img alt=\"%s %s\" src=\"data:image/png;base64,%s\">" % (esc(i["row"]), esc(i["step"]), data))
        except OSError as e:
            parts.append("<p>The picture %s could not be read: %s</p>" % (esc(i["path"]), esc(str(e))))
    parts.append("</body></html>")
    return "\n".join(parts)


def write_page(results, out_dir):
    os.makedirs(out_dir, exist_ok=True)
    path = os.path.join(out_dir, "golden-review.html")
    with open(path, "w", encoding="utf-8") as f:
        f.write(render(scan(results)))
    return path

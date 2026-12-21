#!/usr/bin/env python3
"""Write tolerant variants of step files (lane dev16, 2026-12-16).

On a real screen the device gives `dev state` its text one word at a time for SDK apps (`Input`, `profile:`), where the QEMU guest gives whole
phrases; so `expect-text "Input profile"` fails on a real Mac although the words are drawn. The variant keeps the original untouched and
writes `d16t-NAME.json`: each multi-word `expect-text` becomes one `expect-text` per word (words of 3 letters or more), each multi-word
`expect-no-text` becomes the longest word of the phrase (the check is weaker, so the map entry caps the rows at 70).

  python3 dist/devtest/make-tolerant.py steps/m-usage-ranges-and-empty-state.json ...   -> steps/d16t-m-usage-ranges-and-empty-state.json
"""
import json, os, re, sys

def words(s):
    return [w for w in re.split(r"\s+", s.strip()) if len(re.sub(r"\W", "", w)) >= 3]

def convert(doc):
    out = []
    for st in doc["steps"]:
        if "expect-text" in st and len(st["expect-text"].split()) > 1:
            for w in words(st["expect-text"]) or [st["expect-text"].split()[0]]:
                out.append({"expect-text": w})
        elif "expect-no-text" in st and len(st["expect-no-text"].split()) > 1:
            ws = sorted(words(st["expect-no-text"]), key=len, reverse=True)
            out.append({"expect-no-text": ws[0] if ws else st["expect-no-text"].split()[0]})
        else:
            out.append(st)
    return {"name": "d16t (tolerant, words) " + doc.get("name", ""), "steps": out}

if __name__ == "__main__":
    for p in sys.argv[1:]:
        d = json.load(open(p))
        dst = os.path.join(os.path.dirname(p), "d16t-" + os.path.basename(p))
        json.dump(convert(d), open(dst, "w"), indent=1)
        open(dst, "a").write("\n")
        print(dst)

#!/usr/bin/env python3
"""Builds the static demo site in site/ (GitHub Pages). One command, offline; needs Python 3 with Pillow and numpy (the logo code needs them):

    python3 dist/site/build-site.py            # writes site/*.html, sitemap.xml, robots.txt, img/*.png

Facts come from the repository: FEATURES.md (counts are parsed, never typed), KNOWN-ISSUES.md, the newest release-notes/RELEASE-NOTES-*.md,
docs/ALPHA-SCOPE.md and docs/BETA-SCOPE.md (two earlier snapshots), SECURITY.md. Nothing is fetched; the pages carry one small inline
stylesheet, no script, no font, no tracker. The social card is drawn with the repository's own logo code (dist/brand/draw-logo.py).
dist/site/check-site.py proves the page counts equal FEATURES.md.
"""
import datetime, html, importlib.util, json, os, re

# ---- the ONE place that names the public address (change here when the real Pages address is known) ----
BASE = "https://meisync.github.io/iyakki/"
REPO = "https://github.com/meisync/iyakki"

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
SITE = os.path.join(ROOT, "site")
STATUSES = ["done", "partial", "planned", "blocked", "deprecated"]
# what a person reads: a planned row has not been started
SHOWN = {"planned": "not started"}


def shown(s):
    return SHOWN.get(s, s)


def read(p):
    with open(os.path.join(ROOT, p), encoding="utf-8") as f:
        return f.read()


def esc(s):
    return html.escape(s, quote=True)


# ---------------------------------------------------------------- facts
def parse_features():
    rows = []
    for line in read("FEATURES.md").splitlines():
        if not line.startswith("| F-"):
            continue
        c = [x.strip() for x in line.strip().strip("|").split("|")]
        fid, phase, status = c[0], c[2], c[3]
        if status not in STATUSES:
            raise SystemExit("unreadable status in row %s: %s" % (fid, status))
        m = re.fullmatch(r"(\d+)/(\d+)", c[5])
        if not m:
            raise SystemExit("unreadable Impl/Test in row %s: %s" % (fid, c[5]))
        rows.append((fid, phase, status, int(m.group(1)), int(m.group(2)), c[6]))
    return rows


def avg(vals):
    """Rounded half up, in integers (check-site.py does the same by its own code)."""
    return (2 * sum(vals) + len(vals)) // (2 * len(vals)) if vals else 0


def avg10(vals):
    """The average in tenths of a percent, rounded half up, as text such as 93.4 (the progress page shows the fraction, so small steps are visible)."""
    t = (20 * sum(vals) + len(vals)) // (2 * len(vals)) if vals else 0
    return "%d.%d" % (t // 10, t % 10)


def metrics(rows):
    live = [r for r in rows if r[2] != "deprecated"]
    return dict(live=len(live), impl=avg([r[3] for r in live]), test=avg([r[4] for r in live]), impl_f=avg10([r[3] for r in live]), test_f=avg10([r[4] for r in live]),
                full_impl=sum(1 for r in live if r[3] == 100), full_test=sum(1 for r in live if r[4] == 100),
                passed=sum(1 for r in live if r[5].startswith("passed")), needed=sum(1 for r in live if r[5] == "needed"),
                failed=sum(1 for r in live if r[5].startswith("failed")))


def phase_names():
    m = re.search(r"\*Phase\*: (.*?)\. \*Status\*", read("FEATURES.md"))
    out = {}
    for part in m.group(1).split(" · "):
        k, v = part.split(" ", 1)
        out[k] = v
    return out


def snapshot(path, label):
    m = re.search(r"Derived from `FEATURES.md` on (\d{4}-\d\d-\d\d) \(done (\d+) · partial (\d+) · planned (\d+) · blocked (\d+) · deprecated (\d+) · total (\d+)\)", read(path))
    d, *n = m.groups()
    return {"label": label, "date": d, "counts": dict(zip(STATUSES, map(int, n[:5]))), "total": int(n[5])}


def latest_release():
    def key(f):
        return [int(x) for x in re.findall(r"\d+", f)]
    notes = sorted((f for f in os.listdir(os.path.join(ROOT, "release-notes")) if re.match(r"RELEASE-NOTES-.*\.md$", f)), key=key)
    f = "release-notes/" + notes[-1]
    ver = re.match(r"release-notes/RELEASE-NOTES-(.*)\.md", f).group(1)
    m = re.search(r"\*An OS for agents\.\* [^,\n]*, (\d{4}-\d\d-\d\d)", read(f))
    return ver, f, (m.group(1) if m else "")


def known_issues():
    lines = read("KNOWN-ISSUES.md").splitlines()
    ids = set(re.findall(r"KI-\d{3}", "\n".join(lines)))
    top = []
    start = next(i for i, l in enumerate(lines) if l.startswith("## Do not use it for"))
    end = next(i for i, l in enumerate(lines) if i > start and l.startswith("## "))
    for ln in lines[start:end]:
        m = re.match(r"\* (KI-\d{3}) (?:\[\w+\] ([^|]+?)(?: \||$)|\*\*(.+?)\*\*|([^.]+)\.)", ln)
        if m:
            top.append((m.group(1), (m.group(2) or m.group(3) or m.group(4)).rstrip(".")))
    # the same rules as `iyakki-relcheck known-issues`: entries above the generated appendix, class in square brackets, none = UNTRIAGED
    counts = {"BUG": 0, "UNPROVEN": 0, "LIMIT": 0, "UNTRIAGED": 0}
    for ln in lines:
        if ln.startswith("## Appendix") or "<!-- appendix:start -->" in ln:
            break
        m = re.match(r"\* KI-\d+ \[(\w+)\]", ln)
        if m and m.group(1) in counts:
            counts[m.group(1)] += 1
        elif re.match(r"\* KI-\d+", ln):
            counts["UNTRIAGED"] += 1
    return len(ids), top, counts


# ---------------------------------------------------------------- page frame
CSS = """
@font-face{font-family:"IYAKKI Sans";src:url(fonts/DejaVuSans.ttf) format("truetype");font-weight:400;font-style:normal;font-display:swap}
@font-face{font-family:"IYAKKI Sans";src:url(fonts/DejaVuSans-Bold.ttf) format("truetype");font-weight:600 900;font-style:normal;font-display:swap}
:root{color-scheme:dark;--bg:#141218;--bg2:#110f14;--fg:#e6e0e9;--mut:#cac4d0;--dim:#b0abb8;--card:#211f26;--card2:#2b2930;--line:#49454f;--link:#d0bcff;--acc:#d0bcff;--acc2:#efb8c8;--onacc:#381e72;
--sec:#4a4458;--onsec:#e8def8;--glow:rgba(208,188,255,.16);--shadow:0 1px 2px rgba(0,0,0,.45),0 10px 28px rgba(0,0,0,.35);
--done:#8fd6a0;--partial:#f0b94d;--planned:#a8c7fa;--blocked:#f2b8b5;--deprecated:#938f99;--grad:linear-gradient(120deg,#d0bcff,#efb8c8 70%,#ffd8e4)}
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%;scroll-behavior:smooth;scroll-padding-top:5rem}
body{margin:0;background:var(--bg);color:var(--fg);font:1rem/1.65 Roboto,"IYAKKI Sans","DejaVu Sans",system-ui,sans-serif;
background-image:radial-gradient(60rem 30rem at 85% -5%,var(--glow),transparent 70%),radial-gradient(40rem 24rem at -10% 8%,rgba(239,184,200,.07),transparent 70%),linear-gradient(var(--bg),var(--bg2));background-repeat:no-repeat}
a{color:var(--link);text-underline-offset:.18em}
a:focus-visible,summary:focus-visible{outline:3px solid var(--acc);outline-offset:2px;border-radius:4px}
.skip{position:absolute;left:-999px;top:0;background:var(--acc);color:var(--onacc);padding:.5rem 1rem;z-index:20}
.skip:focus{left:0}
header.top{position:sticky;top:0;z-index:10;background:color-mix(in srgb,var(--bg) 82%,transparent);-webkit-backdrop-filter:saturate(1.4) blur(12px);backdrop-filter:saturate(1.4) blur(12px);border-bottom:1px solid var(--line)}
.wrap,main,footer{max-width:66rem;margin:0 auto;padding-left:20px;padding-right:20px}
header.top .in{max-width:66rem;margin:0 auto;padding:.7rem 20px;display:flex;flex-wrap:wrap;gap:.4rem 1.5rem;align-items:center;justify-content:space-between}
.brand{display:flex;align-items:center;gap:.65rem;font-weight:800;color:var(--fg);text-decoration:none;letter-spacing:.08em}
.brand img{width:44px;height:auto}
nav ul{display:flex;flex-wrap:wrap;gap:.2rem .35rem;list-style:none;margin:0;padding:0}
nav a{display:inline-block;padding:.4rem .8rem;color:var(--fg);text-decoration:none;border-radius:999px;font-weight:500}
nav a:hover{background:var(--card2)}
nav a[aria-current=page]{background:var(--sec);color:var(--onsec);font-weight:700}
h1{font-size:clamp(2rem,6vw,3.5rem);line-height:1.08;margin:1.2rem 0 .8rem;letter-spacing:-.02em;font-weight:800}
h1 .g{background:var(--grad);-webkit-background-clip:text;background-clip:text;color:transparent}
h2{font-size:1.7rem;margin:3rem 0 .8rem;line-height:1.2;letter-spacing:-.01em;display:flex;align-items:center;gap:.6rem}
h2::before{content:"";width:.35rem;height:1.4rem;border-radius:3px;background:var(--acc);flex:none}
h3{font-size:1.1rem;margin:1.2rem 0 .3rem}
.lead{font-size:1.2rem;color:var(--mut);max-width:46rem}
.hero{display:grid;grid-template-columns:minmax(0,1.15fr) minmax(0,.85fr);gap:2rem;align-items:center;padding:2.2rem 0 1rem}
@media (max-width:820px){.hero{grid-template-columns:1fr}}
.pills{display:flex;flex-wrap:wrap;gap:.45rem;margin:0 0 .4rem}
.pill{font-size:.78rem;font-weight:700;letter-spacing:.04em;text-transform:uppercase;padding:.2rem .65rem;border-radius:999px;border:1px solid var(--line);background:var(--card);color:var(--mut)}
.pill.hot{background:var(--acc);color:var(--onacc);border-color:transparent}
.note{background:var(--card);border:1px solid var(--line);border-left:5px solid var(--partial);padding:.85rem 1.1rem;border-radius:10px;margin:1.2rem 0;box-shadow:var(--shadow)}
.btns{display:flex;flex-wrap:wrap;gap:.7rem;margin:1.3rem 0}
.btn{display:inline-block;padding:.7rem 1.4rem;border-radius:999px;border:1.5px solid var(--line);background:var(--card);text-decoration:none;font-weight:650;color:var(--fg);transition:transform .15s,box-shadow .15s,border-color .15s}
.btn:hover{transform:translateY(-2px);border-color:var(--acc);box-shadow:var(--shadow)}
.btn.primary{background:var(--acc);color:var(--onacc);border-color:transparent}
.demo{background:var(--card);border:1px solid var(--line);border-radius:16px;padding:1rem;box-shadow:var(--shadow);position:relative}
.demo::before{content:"";position:absolute;inset:-1px;border-radius:16px;padding:1px;background:var(--grad);-webkit-mask:linear-gradient(#000 0 0) content-box,linear-gradient(#000 0 0);-webkit-mask-composite:xor;mask-composite:exclude;opacity:.55;pointer-events:none}
.demo .bub{border-radius:12px;padding:.55rem .8rem;margin:.4rem 0;font-size:.94rem;max-width:92%}
.demo .me{background:var(--card2);margin-left:auto}
.demo .ai{background:color-mix(in srgb,var(--acc) 12%,var(--card))}
.demo .ask{border:1.5px solid var(--partial);border-radius:12px;padding:.6rem .8rem;margin:.6rem 0 .2rem;background:color-mix(in srgb,var(--partial) 9%,var(--card))}
.demo .ask b{display:block;font-size:.85rem;letter-spacing:.05em;text-transform:uppercase;color:var(--partial)}
.demo .ask code{display:block;margin:.3rem 0}
.demo .acts{display:flex;gap:.4rem;flex-wrap:wrap;margin-top:.4rem}
.demo .acts span{font-size:.82rem;font-weight:650;padding:.2rem .8rem;border-radius:999px;border:1px solid var(--line);background:var(--card)}
.demo .acts span.deny{border-color:var(--blocked);color:var(--blocked)}
.demo .cap{font-size:.8rem;color:var(--mut);margin:.5rem 0 0}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(17rem,100%),1fr));gap:1.1rem;margin:1.1rem 0}
.card{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:1.1rem 1.2rem;box-shadow:var(--shadow);position:relative;overflow:hidden;transition:transform .18s,border-color .18s}
.card::before{content:"";position:absolute;left:0;right:0;top:0;height:3px;background:var(--grad);opacity:.7}
.card:hover{transform:translateY(-3px);border-color:var(--acc)}
.card h3{margin-top:.2rem}
.card p{margin:.3rem 0 0;color:var(--mut)}
.card ul{margin:.3rem 0 0;padding-left:1.1rem;color:var(--mut)}
.card li{margin:.2rem 0}
.tag{font-size:.78rem;font-weight:700;border:1px solid currentColor;border-radius:999px;padding:0 .5rem;color:var(--partial);white-space:nowrap}
.tw{overflow-x:auto;margin:.9rem 0;border:1px solid var(--line);border-radius:12px;background:var(--card);box-shadow:var(--shadow)}
table{border-collapse:collapse;width:100%;min-width:30rem}
caption{text-align:left;color:var(--mut);padding:.7rem .9rem}
th,td{border-bottom:1px solid var(--line);padding:.55rem .8rem;text-align:left;vertical-align:top}
tbody tr:last-child th,tbody tr:last-child td{border-bottom:0}
tbody tr:hover{background:var(--card2)}
td.n,th.n{text-align:right;font-variant-numeric:tabular-nums}
th{background:var(--card2);font-weight:650}
.bar{display:flex;height:1.15rem;border-radius:999px;overflow:hidden;border:1px solid var(--line);margin:.6rem 0 .4rem;background:var(--card2)}
.bar span{display:block;height:100%}
.s-done{background:var(--done)}.s-partial{background:var(--partial)}.s-planned{background:var(--planned)}.s-blocked{background:var(--blocked)}.s-deprecated{background:var(--deprecated)}
.meter{margin:1.2rem 0;background:var(--card);border:1px solid var(--line);border-radius:14px;padding:1rem 1.2rem;box-shadow:var(--shadow)}
.meter .top{display:flex;justify-content:space-between;gap:1rem;font-weight:700;align-items:baseline}.meter .top span:last-child{font-size:2.2rem;font-weight:800;font-variant-numeric:tabular-nums;background:var(--grad);-webkit-background-clip:text;background-clip:text;color:transparent}
.track{height:1.2rem;border-radius:999px;border:1px solid var(--line);background:var(--card2);overflow:hidden}
.fill{display:block;height:100%;border-radius:999px}.fill.fi{background:var(--planned)}.fill.ft{background:var(--done)}
.meter p{margin:.3rem 0 0;color:var(--mut);font-size:.95rem}
dl.legend{display:grid;grid-template-columns:max-content 1fr;gap:.45rem 1.1rem;margin:.8rem 0;background:var(--card);border:1px solid var(--line);border-radius:12px;padding:1rem 1.2rem}dl.legend dt{font-weight:700}dl.legend dd{margin:0;color:var(--mut)}
@media (max-width:520px){dl.legend{grid-template-columns:1fr}}
.key{display:flex;flex-wrap:wrap;gap:.3rem 1.2rem;list-style:none;padding:0;margin:.3rem 0 1rem}
.key i{display:inline-block;width:.85rem;height:.85rem;border-radius:50%;margin-right:.4rem;vertical-align:-.1rem}
.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(8rem,1fr));gap:.9rem;margin:1.1rem 0}
.stat{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:.8rem 1rem;box-shadow:var(--shadow);color:var(--mut);font-size:.92rem}
.stat b{display:block;font-size:2rem;line-height:1.2;font-variant-numeric:tabular-nums;color:var(--fg)}
.shots{border:2px dashed var(--line);border-radius:14px;padding:1.2rem;color:var(--mut);background:var(--card)}
details{margin:.8rem 0}summary{cursor:pointer;font-weight:650;padding:.3rem 0}
ol{padding-left:1.3rem}ol li,ul li{margin:.3rem 0}
footer{margin-top:4rem;padding-top:1.2rem;padding-bottom:2.4rem;border-top:1px solid var(--line);color:var(--mut);font-size:.92rem}
code{background:var(--card2);padding:.08rem .35rem;border-radius:5px;font-size:.92em;word-break:break-word;border:1px solid var(--line)}
@media (max-width:520px){h2{font-size:1.35rem}.brand img{width:36px}nav a{padding:.35rem .55rem}}
@media (prefers-reduced-motion:reduce){*{transition:none!important;scroll-behavior:auto!important}}
"""

NAV = [("index.html", "Home"), ("progress.html", "Progress"), ("privacy.html", "Privacy and security")]
ALT = "The IYAKKI emblem, three steel arrow heads with blue circuit light, and the words IYAKKI, An OS for Agents"


def frame(fname, title, desc, body, ver, absolute=False, jsonld=None, noindex=False):
    pre = BASE if absolute else ""
    url = BASE + ("" if fname == "index.html" else fname)
    nav = "".join('<li><a href="%s%s"%s>%s</a></li>' % (pre, f, ' aria-current="page"' if f == fname else "", esc(t)) for f, t in NAV)
    nav += '<li><a href="%s">Source on GitHub</a></li>' % REPO
    ld = '<script type="application/ld+json">%s</script>\n' % json.dumps(jsonld, indent=1) if jsonld else ""
    robots = '<meta name="robots" content="noindex">\n' if noindex else ""
    return """<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>%(title)s</title>
<meta name="description" content="%(desc)s">
%(robots)s<link rel="canonical" href="%(url)s">
<link rel="icon" type="image/png" href="%(pre)simg/favicon.png">
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#141218">
<meta property="og:type" content="website">
<meta property="og:site_name" content="IYAKKI">
<meta property="og:title" content="%(title)s">
<meta property="og:description" content="%(desc)s">
<meta property="og:url" content="%(url)s">
<meta property="og:image" content="%(base)simg/social-card.png">
<meta property="og:image:alt" content="%(alt)s">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="%(title)s">
<meta name="twitter:description" content="%(desc)s">
<meta name="twitter:image" content="%(base)simg/social-card.png">
<meta name="twitter:image:alt" content="%(alt)s">
<style>%(css)s</style>
%(ld)s</head>
<body>
<a class="skip" href="#main">Skip to the content</a>
<header class="top"><div class="in">
<a class="brand" href="%(pre)sindex.html"><img src="%(pre)simg/logo.png" alt="IYAKKI emblem" width="44" height="25"><span>IYAKKI</span></a>
<nav aria-label="Main"><ul>%(nav)s</ul></nav>
</div></header>
<main id="main">
%(body)s
</main>
<footer>
<p>IYAKKI %(ver)s is an alpha preview for developers and testers, not for production. Licence: <a href="%(repo)s/blob/HEAD/LICENSE">Apache-2.0</a>.
This site is static: no script, no cookies, no tracking, nothing loaded from another site. Colours are the Material dark look of the system; the font is the system's own, DejaVu Sans.</p>
<p><a href="%(repo)s">Source</a> · <a href="%(repo)s/releases">Releases</a> · <a href="%(repo)s/blob/HEAD/SECURITY.md">Security policy</a> · <a href="%(repo)s/blob/HEAD/SUPPORT.md">Support</a></p>
</footer>
</body>
</html>
""" % dict(title=esc(title), desc=esc(desc), robots=robots, url=url, pre=pre, base=BASE, css=CSS.strip(), ld=ld, nav=nav, body=body,
           ver=esc(ver), repo=REPO, alt=esc(ALT))


EXP = '<span class="tag">experimental</span>'


# ---------------------------------------------------------------- index
def page_index(ver, rel_file, rel_date, counts, total, mt):
    body = """
<section class="hero">
<div>
<div class="pills"><span class="pill hot">Alpha %(ver)s</span><span class="pill">Apache-2.0</span><span class="pill">Rust + WebAssembly</span><span class="pill">USB stick or VM</span></div>
<h1>An operating system built for <span class="g">AI agents</span></h1>
<p class="lead">A small, memory-safe operating system built around an AI assistant that is allowed to <em>do</em> things:
safely, visibly and only with your permission.</p>
<div class="btns">
<a class="btn primary" href="%(repo)s/releases">Get the releases</a>
<a class="btn" href="%(repo)s/blob/HEAD/docs/INSTALL-GUIDE.md">Install guide</a>
<a class="btn" href="progress.html">See the progress</a>
<a class="btn" href="%(repo)s/blob/HEAD/docs/KNOWN-LIMITS.md">Known limits</a>
</div>
</div>
<div class="demo" role="img" aria-label="An illustration of an approval card: the assistant wants to run a command and waits for Allow once, Allow for this session or Deny">
<div class="bub me">Tidy my Downloads folder.</div>
<div class="bub ai">I can move 14 old installers into a new folder. Reading is free; moving files needs your say-so.</div>
<div class="ask"><b>Approval needed</b>Move 14 files in Downloads<code>move Downloads/*.dmg to Downloads/old</code>
<div class="acts"><span>Allow once</span><span>Allow for this session</span><span class="deny">Deny</span></div></div>
<p class="cap">Illustration, not a screenshot. No answer means Deny, and the run is written to the audit ledger.</p>
</div>
</section>
<div class="note"><strong>Alpha (%(ver)s%(date)s).</strong> A preview for developers and testers, <strong>not for production</strong>. The installer erases the whole drive you pick.
Many features are partial (%(partial)d of %(total)d rows in the feature matrix; on average %(impl)d%% is written and %(test)d%% is proven, see the progress page) and data formats are not promised to stay stable.
Read the <a href="%(repo)s/blob/HEAD/KNOWN-ISSUES.md">known issues</a> first.</div>

<h2 id="what">What it is</h2>
<p>Today an AI assistant is usually a chat box inside someone else's operating system. It can talk, but anything it does (read a file, call an API, run a command)
is either impossible or happens with whatever power the program around it has. IYAKKI turns that around: the operating system is built for the agent.
The project's aim is to show that an assistant can be useful on a computer (plan your week, read your documents, run <code>kubectl</code> or <code>aws</code>,
try a Python program in a container, play music) without being trusted blindly.</p>

<h2 id="who">Who it is for</h2>
<ul>
<li><strong>Developers and testers</strong> who want to try an assistant that works under a permission model, on their own machine and with the models they choose
(Ollama on the network, or a cloud provider with their own key in an encrypted vault).</li>
<li><strong>People who care about auditability.</strong> The code is Apache-2.0 and the dependencies are permissive; the project keeps a tested boundary between its own code and the base operating system.</li>
<li>Not for production, and not for a machine holding data you cannot lose, while it is alpha.</li>
</ul>

<h2 id="why">Why it is different</h2>
<div class="grid">
<div class="card"><h3>One permission model</h3><p>Each person has a role (administrator, operator, user, guest) and a policy: which apps, folders, network hosts, tools and how many tokens.
The assistant can never do more than the person it works for.</p></div>
<div class="card"><h3>Risky things ask first</h3><p>Reading is free. Writing a file, calling an API, running a program or starting a container pauses for
Allow once, Allow for this session, or Deny. No answer means deny. Every run is recorded in a tamper-evident ledger.</p></div>
<div class="card"><h3>Untrusted code is sandboxed</h3><p>Plugins, tools and model-generated code run in WebAssembly (wasmtime) with a fuel budget, a memory cap and capability tokens,
or in a limited container.</p></div>
<div class="card"><h3>Yours to run</h3><p>It talks only to the models you connect. Nothing is sent anywhere you did not configure.
One program boots from a USB stick, runs in a virtual machine, as a desktop window, or as a container.</p></div>
<div class="card"><h3>Built in-house, permissively licensed</h3><p>The editor, browser engine, archive unpacking, Markdown and more are written by the project,
so the whole stays Apache-2.0 and small enough to audit.</p></div>
</div>

<h2 id="features">Key features, by group</h2>
<p>After signing in you get a launcher of tiles, sorted into groups. Each tile is an app, locked or unlocked by your role.
Status per feature is on the <a href="progress.html">progress page</a>; this is the overview from the README.</p>
<div class="grid">
<div class="card"><h3>Ask and create</h3><ul><li>CHAT with an agent mode: tools, each risky call asks first</li><li>RAG: search your documents with citations</li><li>SKILLS, CALENDAR, TALES (story teller), VOICE, LAB</li></ul></div>
<div class="card"><h3>Build</h3><ul><li>AI IDE: editor, terminal, feature board, Kubernetes view, approved Deploy flow</li><li>GIT, FLOWS (workflows), K8S, EDIT, CLI, MCP, RUNS (history of every agent run)</li></ul></div>
<div class="card"><h3>Media</h3><ul><li>BROWSER: in-house engine, plus an optional full WebKit engine</li><li>RADIO, MEDIA, CAMERA</li></ul></div>
<div class="card"><h3>Data</h3><ul><li>DATA: open large CSV/TSV/JSON-lines tables</li><li>DASH: read-only dashboards over Prometheus, Elasticsearch/OpenSearch, ClickHouse and DuckDB</li><li>USAGE: token use per model</li></ul></div>
<div class="card"><h3>Devices and system</h3><ul><li>SYSTEM, DISKS, NET SCAN, MESH, USERS (roles, limits, audit log), STORE</li><li>Bluetooth written in-house; encrypted home folders; lock screen</li></ul></div>
<div class="card"><h3>Where it runs</h3><ul><li>Desktop window on Linux</li><li>USB stick on a PC or Mac</li><li>QEMU virtual machine</li><li>Browser front end, Docker, K3s</li></ul></div>
</div>
<p>Marked experimental in the product and in the documents, and off unless you switch them on: the wake phrase of the My IYAKKI voice session (%(exp)s), the Gemini voice assistant and provider (%(exp)s),
the client family, that is Connect a client and its window program (%(exp)s), the SDK-built versions of the Edit and Cli tiles (%(exp)s), WASM tiles, Fleet and the model router (%(exp)s).
Linux programs in a sandbox are alpha and untried on a device. What is limited, unproven or parked is written for newcomers in the <a href="%(repo)s/blob/HEAD/docs/KNOWN-LIMITS.md">known limits</a>.</p>

<h2 id="hardware">What has been tried on real hardware</h2>
<p>From the <a href="%(repo)s/blob/HEAD/%(rel)s">release notes</a>: the alpha.2 USB image booted on four real computers (a Mac mini 2018, a MacBook Pro 14,1, an HP laptop and a Lenovo laptop),
and most of what was tried on real hardware was tried on the Mac mini. Bluetooth pairing, phone sound and tether were tried on the MacBook Pro 14,1. Everything else in the changelog is checked by tests and fakes only;
the known issues say what is unproven. Secure Boot is verified in QEMU only on most machines.</p>

<h2 id="try">Install it</h2>
<ol>
<li><strong>Get the files</strong> from the <a href="%(repo)s/releases/latest">latest release</a>: <code>install.sh</code> and the writer <code>iyakki-usbwrite-VERSION-linux-x86_64</code>. The image, <code>SHA256SUMS</code> and <code>SHA256SUMS.sig</code> are fetched and checked for you.</li>
<li><strong>Write a stick</strong> (a spare USB stick or SSD of 4 GB or more; it is erased). On Linux or a Mac run <code>sh install.sh x86_64</code>. It downloads the image, checks the signature and the sums, lists the disks and asks you to type the name of the disk to erase (the writer asks a second time). Never pick your computer's own disk.</li>
<li><strong>Start from the stick</strong> with the firmware boot menu (hold Option on an Intel Mac). With Secure Boot on, <a href="%(repo)s/blob/HEAD/docs/SECURE-BOOT.md">enrol the project key once</a> or turn Secure Boot off.</li>
<li><strong>First start:</strong> make the administrator account and sign in. The stick gets its own data volume, so your account and files are there after a restart. Then add a model in Settings, then Models.</li>
</ol>
<p>Other ways in: the <a href="%(repo)s/blob/HEAD/docs/INSTALL-GUIDE.md">install guide</a> (which image fits which machine, Raspberry Pi 5, AMD KV260, a virtual machine, the desktop window on Linux), the <a href="%(repo)s/blob/HEAD/docs/QUICKSTART.md">quickstart</a>, and the <a href="%(repo)s/blob/HEAD/docs/RECOVERY-GUIDE.md">recovery guide</a> if it does not start or you lose a password or a key.</p>
<p><strong>The USB installer erases the drive you choose.</strong> Do not use it on a machine that holds anything you cannot lose.</p>

<h2 id="screens">Screenshots</h2>
<div class="shots" role="note"><p>Screenshots are added here once they are taken from a real image. This first version of the page has none.</p></div>
<!-- Screenshot slots (see site/img/README): launcher, chat-approval, ide, boot-menu. None is used yet. -->

<h2 id="more">More</h2>
<ul>
<li><a href="%(repo)s/blob/HEAD/docs/INSTALL-GUIDE.md">Install guide</a> · <a href="%(repo)s/blob/HEAD/docs/RECOVERY-GUIDE.md">Recovery guide</a> · <a href="%(repo)s/blob/HEAD/docs/KNOWN-LIMITS.md">Known limits</a> · <a href="%(repo)s/blob/HEAD/docs/TESTED-HARDWARE.md">Tested hardware</a></li>
<li><a href="%(repo)s/blob/HEAD/docs/ARCHITECTURE.md">Architecture</a> · <a href="%(repo)s/blob/HEAD/docs/INDEX.md">All documentation</a> · <a href="%(repo)s/blob/HEAD/CHANGELOG.md">Changelog</a></li>
<li><a href="progress.html">Progress and roadmap</a> · <a href="privacy.html">Privacy and security</a> · <a href="%(repo)s/blob/HEAD/CONTRIBUTING.md">Contributing</a></li>
</ul>
""" % dict(ver=esc(ver), date=(", " + rel_date) if rel_date else "", partial=counts["partial"], total=total, impl=mt["impl"], test=mt["test"], repo=REPO, rel=rel_file, exp=EXP)
    desc = "IYAKKI is an AI-first desktop operating system written in Rust and WebAssembly: an assistant that can act on your computer under a permission model, with approvals and a tamper-evident ledger. Apache-2.0 alpha."
    ld = {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": "IYAKKI",
        "alternateName": "IYAKKI, An OS for Agents",
        "description": "An operating system for AI agents, written in Rust and WebAssembly. Alpha preview for developers and testers.",
        "applicationCategory": "DeveloperApplication",
        "operatingSystem": "Linux (x86_64); USB boot image; QEMU virtual machine",
        "softwareVersion": ver,
        "license": "https://www.apache.org/licenses/LICENSE-2.0",
        "url": BASE,
        "codeRepository": REPO,
        "downloadUrl": REPO + "/releases",
        "image": BASE + "img/social-card.png",
        "isAccessibleForFree": True,
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
    }
    return frame("index.html", "IYAKKI: an operating system built for AI agents", desc, body, ver, jsonld=ld)


# ---------------------------------------------------------------- progress
def bar(counts, total):
    spans = "".join('<span class="s-%s" style="width:%.3f%%"></span>' % (s, 100.0 * counts[s] / total) for s in STATUSES if counts[s])
    return '<div class="bar" role="img" aria-label="%s">%s</div>' % (esc(", ".join("%s %d" % (s, counts[s]) for s in STATUSES)), spans)


def stack(kind, rows):
    """A stacked bar for one question (written / proven): Complete, In progress, Planned, Not taken. rows: (id, phase, status, impl, test, manual)."""
    idx = 3 if kind == "impl" else 4
    names = ("Written", "In progress", "Planned", "Not taken") if kind == "impl" else ("Proven", "In progress", "Not tested yet", "Not taken")
    c = [0, 0, 0, 0]
    for r in rows:
        if r[2] == "deprecated":
            c[3] += 1
        elif r[idx] >= 100:
            c[0] += 1
        elif r[idx] > 0:
            c[1] += 1
        else:
            c[2] += 1
    tot = sum(c) or 1
    cls = ("done", "partial", "planned", "deprecated")
    spans = "".join('<span class="s-%s" style="width:%.3f%%"></span>' % (cls[i], 100.0 * c[i] / tot) for i in range(4) if c[i])
    label = "%s: %s" % ("Implementation" if kind == "impl" else "Tested", ", ".join("%s %d" % (names[i], c[i]) for i in range(4)))
    legend = "".join('<li><i class="s-%s"></i><b data-stack="%s-%d">%d</b> %s</li>' % (cls[i], kind, i, c[i], names[i]) for i in range(4))
    return '<div class="bar" role="img" aria-label="%s">%s</div><ul class="key">%s</ul>' % (esc(label), spans, legend)


def status_row(label, counts, total, attr=""):
    cells = "".join('<td class="n">%d</td>' % counts[s] for s in STATUSES)
    return '<tr%s><th scope="row">%s</th>%s<td class="n">%d</td></tr>' % (attr, label, cells, total)


def group_rows():
    """Impl/Test per group of the owner's targets (CORE; SDK building blocks; APPS = rows "<APP> on the (UI) SDK" or "The full <APP> screen as/on ..."), parked rows
    (docs/development/parked-rows.txt) left out, as dist/features/progress-stats.py counts them. Returns (parked_count, [(name, rows, impl_f, test_f, test70)])."""
    parked = set()
    pf = os.path.join(ROOT, "docs", "development", "parked-rows.txt")
    if os.path.exists(pf):
        parked = {x.strip() for x in read("docs/development/parked-rows.txt").splitlines() if x.strip() and not x.startswith("#")}
    live, n_parked = [], 0
    for line in read("FEATURES.md").splitlines():
        if not line.startswith("| F-"):
            continue
        c = [x.strip() for x in line.strip().strip("|").split("|")]
        m = re.fullmatch(r"(\d+)/(\d+)", c[5])
        if not m or c[3] == "deprecated":
            continue
        if c[0] in parked:
            n_parked += 1
            continue
        live.append((c[0], re.sub(r"[`*]", "", c[1]), int(m.group(1)), int(m.group(2))))
    def grp(r):
        a = r[0].split("-")[1]
        if a == "CORE":
            return "CORE"
        if a == "SDK":
            return "APPS" if (re.match(r"^[A-Z][A-Z0-9 /&-]{2,} on the (UI )?SDK", r[1]) or re.match(r"^The full [A-Z ]+ (screen )?(as|on)", r[1])) else "SDK"
        return "OTHER"
    out = [("All features", live)]
    for k, label in (("CORE", "Core"), ("SDK", "SDK building blocks"), ("APPS", "Apps on the SDK")):
        out.append((label, [r for r in live if grp(r) == k]))
    return n_parked, [(n, len(v), avg10([r[2] for r in v]), avg10([r[3] for r in v]), sum(1 for r in v if r[3] >= 70)) for n, v in out if v]


def page_progress(ver, rows, rel_file):
    total = len(rows)
    counts = {s: sum(1 for r in rows if r[2] == s) for s in STATUSES}
    names = phase_names()
    by_phase, by_area = {}, {}
    for fid, ph, st, *_ in rows:
        by_phase.setdefault(ph, {s: 0 for s in STATUSES})[st] += 1
        by_area.setdefault(fid.split("-")[1], {s: 0 for s in STATUSES})[st] += 1
    snaps = [snapshot("docs/ALPHA-SCOPE.md", "Derived for alpha.1"), snapshot("docs/BETA-SCOPE.md", "Beta scope")]
    th = "".join('<th scope="col" class="n">%s</th>' % shown(s) for s in STATUSES)
    thead = '<tr><th scope="col">%%s</th>%s<th scope="col" class="n">total</th></tr>' % th
    stats = "".join('<div class="stat"><b data-status="%s">%d</b>%s</div>' % (s, counts[s], shown(s)) for s in STATUSES) + '<div class="stat"><b data-status="total">%d</b>total</div>' % total
    key = "".join('<li><i class="s-%s"></i>%s</li>' % (s, shown(s)) for s in STATUSES)
    phase_rows = "".join(status_row("%s %s" % (esc(k), esc(names.get(k, ""))), by_phase[k], sum(by_phase[k].values()), ' data-phase="%s"' % esc(k))
                         for k in sorted(by_phase, key=lambda k: int(k[1:])))
    area_rows = "".join(status_row("<code>%s</code>" % esc(k), v, sum(v.values())) for k, v in sorted(by_area.items()))
    snap_rows = "".join(status_row("%s, %s" % (esc(s["label"]), s["date"]), s["counts"], s["total"]) for s in snaps)
    snap_rows += status_row("<strong>Now</strong> (FEATURES.md)", counts, total, ' data-now="1"')
    mt = metrics(rows)
    areas = {}
    for r in rows:
        if r[2] != "deprecated":
            areas.setdefault(r[0].split("-")[1], []).append(r)
    area_impl_rows = "".join(
        '<tr data-area="%s"><th scope="row"><code>%s</code></th><td class="n">%d</td><td class="n">%d</td><td class="n">%d%%</td><td class="n">%d%%</td><td class="n">%d</td><td class="n">%d</td></tr>' % (
            esc(k), esc(k), len(v), sum(1 for r in v if r[2] == "planned"), avg([r[3] for r in v]), avg([r[4] for r in v]), sum(1 for r in v if r[5] == "needed"), sum(1 for r in v if r[5].startswith("passed")))
        for k, v in sorted(areas.items()))
    n_parked, grp_stats = group_rows()
    group_rows_html = "".join('<tr data-group="%s"><th scope="row">%s</th><td class="n">%d</td><td class="n">%s%%</td><td class="n">%s%%</td><td class="n">%d</td></tr>' % (esc(n), esc(n), c, i, te, k)
                              for n, c, i, te, k in grp_stats)
    n_ki, top, kc = known_issues()
    ki_counts = "".join('<tr><th scope="row">%s</th><td class="n">%d</td></tr>' % (k, kc[k]) for k in ("BUG", "UNPROVEN", "LIMIT", "UNTRIAGED"))
    n_open = sum(kc.values())
    ki = "".join("<li><strong>%s</strong> %s.</li>" % (esc(a), esc(b)) for a, b in top)
    body = """
<h1>Progress</h1>
<p class="lead">Generated from the project's feature matrix, <a href="%(repo)s/blob/HEAD/FEATURES.md"><code>FEATURES.md</code></a>: one row per feature, each with a status and the tests that prove it.
The numbers below are read from that file by <code>dist/site/build-site.py</code>; they are not typed by hand.</p>
<div class="note">The matrix has no per-release column, so there is no honest count per alpha for each row. The section on earlier snapshots uses the totals the project's own scope documents quote on the date they were written.
Most rows are <code>partial</code>: some of it works and the notes in the matrix say what is missing. The numbers come from the columns Impl/Test and Manual of the project's working feature matrix as of %(asof)s; the <code>FEATURES.md</code> in this repository catches up with each release. Nothing here is typed by hand.</div>

<h2 id="overall">How far along it is</h2>
<p>Two separate questions for every feature: how much of it is <em>written</em>, and how much of it is <em>proven to work</em>. Averages over the %(live)d features that are not deprecated.</p>
<div class="meter"><div class="top"><span>Implementation</span><span data-metric="impl">%(impl_f)s%%</span></div>
%(stack_impl)s
<p><b data-metric="full-impl">%(full_impl)d</b> of %(live)d features are fully written (code implemented).</p></div>
<div class="meter"><div class="top"><span>Tested</span><span data-metric="test">%(test_f)s%%</span></div>
%(stack_test)s
<p><b data-metric="full-test">%(full_test)d</b> of %(live)d features are fully proven (fully tested).</p></div>
<div class="stats">
<div class="stat"><b data-metric="passed">%(passed)d</b>seen on real hardware (manual test passed)</div>
<div class="stat"><b data-metric="needed">%(needed)d</b>waiting for a manual test</div>
<div class="stat"><b data-metric="failed">%(failed)d</b>manual test failed</div>
</div>

<h2 id="legend">What the numbers mean</h2>
<dl class="legend">
<dt>Impl</dt><dd>How much of the feature's behaviour is written, 0 to 100.</dd>
<dt>Test 0</dt><dd>Nothing is tested yet.</dd>
<dt>Test 30</dt><dd>Only parts are tested, with fakes or unit tests; or it has not been tried for real.</dd>
<dt>Test 50</dt><dd>The behaviour is tested end to end, still on fakes.</dd>
<dt>Test 70</dt><dd>Run against the real thing at least in part: a real core, a virtual-machine boot, the browser harness or a real device, though not everything the feature promises.</dd>
<dt>Test 100</dt><dd>Also seen working on the real hardware or screen it is for, or a manual test is recorded as passed. Features that need no hardware reach 100 by tests alone.</dd>
<dt>Manual none</dt><dd>No manual test is needed.</dd>
<dt>Manual needed</dt><dd>A person, or the test Mac mini or stick, must try it.</dd>
<dt>Manual passed</dt><dd>Tried by hand with the date and the machine recorded.</dd>
<dt>Manual failed</dt><dd>Tried and failed; a known issue (KI-number) says what.</dd>
</dl>

<h2 id="groups">By group</h2>
<div class="tw"><table><caption>Averages over the features of each group that are not deprecated. %(n_parked)d features the project has parked on purpose are left out of these numbers, which is why they are higher than the all-features meters above (those count every feature, parked and not started included). Core is the system service, SDK building blocks are the parts apps are made from, Apps are the screens built on them.</caption>
<thead><tr><th scope="col">Group</th><th scope="col" class="n">Features</th><th scope="col" class="n">Impl</th><th scope="col" class="n">Test</th><th scope="col" class="n">Tested at 70 or more</th></tr></thead>
<tbody>%(group_rows_html)s</tbody></table></div>

<h2 id="areas">By feature area</h2>
<div class="tw"><table><caption>Averages over the features of each area that are not deprecated. Area codes are the middle part of an ID such as F-CORE-01.</caption>
<thead><tr><th scope="col">Area</th><th scope="col" class="n">Features</th><th scope="col" class="n">Not started</th><th scope="col" class="n">Impl</th><th scope="col" class="n">Test</th><th scope="col" class="n">Manual needed</th><th scope="col" class="n">Manual passed</th></tr></thead>
<tbody>%(area_impl_rows)s</tbody></table></div>

<h2 id="now">Status counts now (%(ver)s)</h2>
<p>A feature is <code>done</code> only when it is fully written (code implemented), fully proven (fully tested) and needs no open manual test; everything else with some work done is <code>partial</code>.</p>
<p>On 2026-11-12 about thirty large features were split: the part that is built stays in its row, and the part that is not built became its own <code>not started</code> row. That is why the total and the not-started count went up; no work was removed.</p>
<div class="stats">%(stats)s</div>
%(bar)s
<ul class="key" aria-label="Colour key">%(key)s</ul>

<h2 id="snapshots">Earlier snapshots</h2>
<div class="tw"><table><caption>Totals quoted in docs/ALPHA-SCOPE.md and docs/BETA-SCOPE.md, and now. The matrix grows as features are added.</caption>
<thead>%(thead_s)s</thead><tbody>%(snap_rows)s</tbody></table></div>

<h2 id="phases">Feature groups by phase</h2>
<div class="tw"><table><caption>Rows per phase of the matrix and their status.</caption>
<thead>%(thead_p)s</thead><tbody>%(phase_rows)s</tbody></table></div>
<details><summary>All %(n_areas)d feature areas</summary>
<div class="tw"><table><caption>Rows per area code (the middle part of an ID such as F-CORE-01).</caption>
<thead>%(thead_a)s</thead><tbody>%(area_rows)s</tbody></table></div></details>

<h2 id="issues">Known issues in short</h2>
<p>The honest list is <a href="%(repo)s/blob/HEAD/KNOWN-ISSUES.md">KNOWN-ISSUES.md</a>; it names %(n_ki)d numbered issues (KI-numbers), grouped by hardware, browser and media, assistant, security, install and tests.
Its first section, "Do not use it for", says:</p>
<ul>%(ki)s</ul>
<h3 id="issue-counts">Known issues: %(n_open)d</h3>
<p>Open entries by class: a <strong>BUG</strong> is wrong behaviour we know about, <strong>UNPROVEN</strong> is code that is written but not yet tried on real hardware or a real service, a <strong>LIMIT</strong> is something the product does not do by design for now, and <strong>UNTRIAGED</strong> entries are still waiting to be sorted. The goal is zero.</p>
<div class="tw"><table><caption>Open known issues by class.</caption><thead><tr><th scope="col">Class</th><th scope="col">Entries</th></tr></thead><tbody>%(ki_counts)s</tbody></table></div>
<p>From the <a href="%(repo)s/blob/HEAD/%(rel)s">release notes</a>, known limits include: the wake phrase has no real-voice measurement and should stay off;
the encrypted home folder is a first version (whole-disk encryption and TPM sealing are not built); Secure Boot is verified in QEMU only on most machines.</p>

<h2 id="roadmap">Roadmap</h2>
<p>Taken only from documents that are public in the repository. Plans can change.</p>
<h3>alpha.3 (in progress)</h3>
<ul>
<li>Browser sound as a low-latency live source of the mixer, to fix the lag and the tail after stopping (KI-085; tested with a fake sink, not on hardware).</li>
<li>Driver and firmware downloads fail within seconds with a plain message when there is no network (KI-083; tested, not yet on hardware).</li>
<li>A covered camera is reported as such instead of a bare black picture (KI-082), and the Bluetooth headline stops saying a firmware file is missing when the controller works (KI-084).</li>
<li>Client devices (%(exp)s, off unless switched on): a browser page and the <code>iyakki-connect</code> window program, with sound, clipboard, camera frames and the client's own camera and microphone as sources.
Tried on Linux with headless Chrome and fakes only (KI-088, KI-089).</li>
<li>Bundles with <code>requires</code> ranges and wizards in tile packages (data and checks only), and a developer-mode standing restart grant.</li>
</ul>
<h3>alpha.4 (plan only, nothing built)</h3>
<ul>
<li>Support for multiple languages: a framework so that a person or community can build a language as an installable pack (screen text, formats, fonts, keyboard and voice), with tools to make and test it.
Not machine translation; English complete, a pseudo-locale and one small sample pack. See <a href="%(repo)s/blob/HEAD/docs/development/I18N-PLAN.md">the plan</a>.</li>
</ul>
<h3>Before 1.0</h3>
<p>The v1.0.0 gate and the open decisions are in <a href="%(repo)s/blob/HEAD/docs/project/BACKLOG.md">the backlog</a> and <a href="%(repo)s/blob/HEAD/docs/BETA-SCOPE.md">the beta scope</a>.</p>
""" % dict(asof=datetime.date.today().isoformat(), repo=REPO, ver=esc(ver), area_impl_rows=area_impl_rows, n_parked=n_parked, group_rows_html=group_rows_html, impl=mt["impl"], test=mt["test"], impl_f=mt["impl_f"], test_f=mt["test_f"], live=mt["live"], full_impl=mt["full_impl"], stack_impl=stack("impl", rows), stack_test=stack("test", rows),
           full_test=mt["full_test"], passed=mt["passed"], needed=mt["needed"], failed=mt["failed"], stats=stats, bar=bar(counts, total), key=key, thead_s=thead % "Snapshot", snap_rows=snap_rows,
           thead_p=thead % "Phase", phase_rows=phase_rows, thead_a=thead % "Area", area_rows=area_rows, n_areas=len(by_area), n_ki=n_ki, ki=ki, ki_counts=ki_counts, n_open=n_open,
           rel=rel_file, exp=EXP)
    desc = "Progress of IYAKKI, the AI-first operating system: feature counts by status generated from the project's feature matrix (%d rows), known issues in short, and the alpha.3 and alpha.4 roadmap." % total
    return frame("progress.html", "IYAKKI progress: feature status and roadmap", desc, body, ver)


# ---------------------------------------------------------------- privacy / 404
def page_privacy(ver):
    body = """
<h1>Privacy and security</h1>
<p class="lead">This site does not track you.</p>
<h2 id="privacy">Privacy of this site</h2>
<ul>
<li>No analytics, no cookies, no scripts, no web fonts, no embedded content, nothing loaded from another site. Every page is plain HTML with one small stylesheet inside it.</li>
<li>The pages are served by GitHub Pages. GitHub, like any web host, sees the requests it serves; its own policies apply to that and this project does not receive that data.</li>
<li>Links to the repository, the releases and the documents leave this site and go to GitHub.</li>
</ul>
<h2 id="software">Privacy of the software</h2>
<p>IYAKKI talks only to the models and services you connect, and secrets live in encrypted vaults. The assistant is told that a secret exists, never its value.
Details: <a href="%(repo)s/blob/HEAD/SECURITY.md">SECURITY.md</a> and <a href="%(repo)s/blob/HEAD/BOUNDARY.md">BOUNDARY.md</a>.</p>
<h2 id="security">Security</h2>
<ul>
<li><strong>Report a vulnerability</strong> privately, with GitHub's private vulnerability reporting on the repository (Security, then Report a vulnerability). Please do not open a public issue for a security problem.
The policy promises an acknowledgement within 7 days. Read <a href="%(repo)s/blob/HEAD/SECURITY.md">SECURITY.md</a> for what to include.</li>
<li>Agents are treated as untrusted: roles, scopes, budgets and approvals; guests run in a WebAssembly sandbox; network access goes through an allow-listed egress proxy.</li>
<li>Releases are signed (<code>SHA256SUMS</code>, <code>release.json</code> and their signatures); verify before you write an image.</li>
</ul>
<div class="note"><strong>What the alpha does not promise.</strong> No security review by anyone outside the project, no penetration test, no Secure Boot on most real machines, no encryption of the whole data volume
(vaults and, where switched on, per-person home folders are encrypted), and formats may change between alphas. The full list is in <a href="%(repo)s/blob/HEAD/SECURITY.md">SECURITY.md</a>.</div>
""" % dict(repo=REPO)
    desc = "Privacy and security of IYAKKI: this site has no tracking, no cookies and no third-party content, and the security policy says how to report a vulnerability privately."
    return frame("privacy.html", "IYAKKI privacy and security", desc, body, ver)


def page_404(ver):
    body = """
<h1>Page not found</h1>
<p class="lead">There is no page at this address.</p>
<ul>
<li><a href="%(b)sindex.html">Home</a></li>
<li><a href="%(b)sprogress.html">Progress</a></li>
<li><a href="%(b)sprivacy.html">Privacy and security</a></li>
<li><a href="%(r)s">The repository</a></li>
</ul>
""" % dict(b=BASE, r=REPO)
    return frame("404.html", "Page not found: IYAKKI", "This page does not exist. Go to the IYAKKI home page, the progress page or the repository.", body, ver, absolute=True, noindex=True)


# ---------------------------------------------------------------- images
def draw_images():
    from PIL import Image, ImageDraw, ImageFont
    spec = importlib.util.spec_from_file_location("draw_logo", os.path.join(ROOT, "dist", "brand", "draw-logo.py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    emblem = m.draw_emblem()                       # transparent
    os.makedirs(os.path.join(SITE, "img"), exist_ok=True)
    emblem.resize((176, 98), Image.LANCZOS).save(os.path.join(SITE, "img", "logo.png"), optimize=True)
    fav = Image.new("RGBA", (64, 64), (0, 0, 0, 0))
    e = emblem.resize((64, 36), Image.LANCZOS)
    fav.paste(e, (0, 14), e)
    fav.save(os.path.join(SITE, "img", "favicon.png"), optimize=True)
    card = Image.new("RGBA", (1200, 630), (30, 32, 36, 255))
    d = ImageDraw.Draw(card)
    em = emblem.resize((520, 290), Image.LANCZOS)
    card.alpha_composite(em, (50, 170))
    fdir = os.path.join(ROOT, "crates", "iyakki-shell", "assets")
    bold = os.path.join(fdir, "DejaVuSans-Bold.ttf")
    reg = os.path.join(fdir, "DejaVuSans.ttf")
    card = card.convert("RGB")
    d = ImageDraw.Draw(card)
    d.text((620, 175), "IYAKKI", font=ImageFont.truetype(bold, 92), fill=(236, 240, 246))
    d.text((622, 290), "An OS for Agents", font=ImageFont.truetype(bold, 40), fill=(127, 188, 255))
    s = ImageFont.truetype(reg, 28)
    d.text((622, 360), "Rust and WebAssembly.", font=s, fill=(190, 198, 210))
    d.text((622, 400), "Permissions, approvals, a ledger.", font=s, fill=(190, 198, 210))
    d.text((622, 480), "Apache-2.0 alpha preview", font=s, fill=(150, 160, 175))
    card.save(os.path.join(SITE, "img", "social-card.png"), optimize=True)


def write(name, text):
    p = os.path.join(SITE, name)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w", encoding="utf-8") as f:
        f.write(text)


def main():
    rows = parse_features()
    ver, rel_file, rel_date = latest_release()
    counts = {s: sum(1 for r in rows if r[2] == s) for s in STATUSES}
    draw_images()
    write("index.html", page_index(ver, rel_file, rel_date, counts, len(rows), metrics(rows)))
    # on a development line (Cargo version ends in -dev) the counts are the development line's, not the release's: say so in the heading
    m_cargo = re.search(r'^version = "([^"]+)"', read("Cargo.toml"), re.M)
    cargo_ver = m_cargo.group(1) if m_cargo else ""
    progress_ver = f"{cargo_ver}, the development line after {ver}" if cargo_ver.endswith("-dev") else ver
    write("progress.html", page_progress(progress_ver, rows, rel_file))
    write("privacy.html", page_privacy(ver))
    write("404.html", page_404(ver))
    write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
          + "".join("  <url><loc>%s%s</loc></url>\n" % (BASE, p) for p in ["", "progress.html", "privacy.html"]) + "</urlset>\n")
    write("robots.txt", "User-agent: *\nAllow: /\n\nSitemap: %ssitemap.xml\n" % BASE)
    write(".nojekyll", "")
    # the site's own font: the UI font of the operating system (DejaVu Sans, Bitstream Vera licence), served from the site itself, nothing loaded from another site
    import shutil
    os.makedirs(os.path.join(SITE, "fonts"), exist_ok=True)
    for src, dst in (("DejaVuSans.ttf", "DejaVuSans.ttf"), ("DejaVuSans-Bold.ttf", "DejaVuSans-Bold.ttf"), ("DEJAVU-LICENSE.txt", "LICENSE-DejaVu.txt")):
        shutil.copyfile(os.path.join(ROOT, "crates", "iyakki-shell", "assets", src), os.path.join(SITE, "fonts", dst))
    # Google Search Console ownership file (HTML-file method); remove this line and the file once the site is verified and the owner says so
    write("google30a427f5c6eda0d9.html", "google-site-verification: google30a427f5c6eda0d9.html")
    write("img/README", """Screenshot slots (none is used yet; screenshots are added last, from a real image).

Name a file exactly like this, 1280 px wide, PNG, and give it alt text where site/index.html (section Screenshots) uses it:

  shot-launcher.png        the launcher with its tiles and group chips
  shot-chat-approval.png   a chat tool call waiting for Allow once / Allow for this session / Deny
  shot-ide.png             the AI IDE workspace
  shot-boot-menu.png       the boot menu of the USB image

Generated by dist/site/build-site.py: logo.png, favicon.png, social-card.png (drawn from dist/brand/draw-logo.py). Do not edit those by hand.
""")
    print("wrote site/ (%d feature rows: %s)" % (len(rows), ", ".join("%s %d" % (s, counts[s]) for s in STATUSES)))


if __name__ == "__main__":
    main()

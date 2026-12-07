"""Data of the screen scenarios (lane scn-screen, 2026-12-04): the Home layout of the lean image and the scenario list. Logic lives in screen_scenarios.py."""

# The Home groups in Tab order and the tiles of each group in grid order (observed on the release-candidate lean image's screen, 2026-12-04; the layout table is TILES in crates/iyakki-shell/src/shell.rs).
HOME_GROUPS = [
    ("Ask & Create", ["CHAT", "RAG", "SKILLS", "CALENDAR", "LAB", "LEARN"]),
    ("Build", ["MCP", "CLI", "EDIT", "RUNS", "AI IDE", "FLOWS", "K8S", "GIT", "DEV TOOLS", "SAMPLE", "MARKDOWN", "FILES"]),
    ("Media", ["BROWSER", "CAMERAS", "PDF"]),
    ("Data", ["USAGE", "DATA", "DASH"]),
    ("Devices & System", ["USERS", "NET SCAN", "MESH", "SYSTEM", "STORE", "DISKS", "LINUX WINDOW", "DOCTOR", "REMOTE FILES", "AUTH", "FIREWALL", "HOST FILES", "CHECK-UP"]),
]

# Words may hold the date of the day the scenario runs (the guest's clock follows this PC's, UTC): {month_year} "december 2026", {next_month_year} "january 2027", {today_long} "saturday 5 december"
# (expanded by screen_scenarios.expand_date_words; a scenario must not name a date).
# One scenario: id, app, the tile to open from Home (None: stay on Home), the rows it shows and a list of steps. A step is a key walk (screen_scenarios.parse_keys) and the words
# that must be read from the screendump afterwards: all (every one), any (one of), has (pieces of the text with spaces taken out), none (must not be there).
# The first step of a scenario with a tile is the opening itself (no words). Coordinates are for the 1280x800 guest screen.
# Pages in the Settings side list of the alpha.14 lean image (read off its screen 2026-12-06).
SETTINGS_PAGES = 81

SCENARIOS = [
    {"id": "cal-plan-clock", "app": "CALENDAR", "tile": "CALENDAR", "rows": ["F-SDK-223"], "steps": [
        {"keys": "", "all": ["{month_year}", "nothing planned", "alarms"]},
        {"keys": "pgdn", "all": ["{next_month_year}"], "none": ["{month_year}"]},
        {"keys": "t", "all": ["{month_year}", "{today_long}"]},
        {"keys": "n t:Dentist_visit ctrl-s", "all": ["dentist visit"], "none": ["nothing planned"]},
        {"keys": "a", "any": ["alarms hidden"]},
        {"keys": "a d", "all": ["delete the event", "press y to confirm"]},
        {"keys": "y", "all": ["nothing planned"]},
        {"keys": "tab", "all": ["no alarm is set", "press n to set one"]},
    ]},
    {"id": "devtools-json-base64-hash", "app": "DEV TOOLS", "tile": "DEV TOOLS", "rows": ["F-SDK-912"], "steps": [
        {"keys": "t:{\"b\":2,\"a\":[1,2]} f5", "all": ["output 7 lines"]},
        {"keys": "esc down down f5", "has": ["eyji", "joylcj"]},
    ]},
    {"id": "checkup-skip", "app": "CHECK-UP", "tile": "CHECK-UP", "rows": ["F-SDK-911"], "steps": [
        {"keys": "", "all": ["14 not done yet", "touch screen", "graphics card for models"]},
        {"keys": "k", "all": ["1 skipped", "13 not done yet"]},
    ]},
    {"id": "doctor-share", "app": "DOCTOR", "tile": "DOCTOR", "rows": ["F-SDK-901"], "steps": [
        {"keys": "", "all": ["everything checked is fine", "manual tests"]},
        {"keys": "s", "all": ["compatibility", "kernel", "variant"]},
    ]},
    {"id": "system-pages", "app": "SYSTEM", "tile": "SYSTEM", "rows": ["F-SDK-910"], "steps": [
        {"keys": "", "all": ["processor", "memory", "load and uptime", "data disk", "system disk"]},
        {"keys": "4", "all": ["processor and memory", "qemu virtual cpu", "display"]},
        {"keys": "2", "all": ["kworker", "pid", "user", "cpu"]},
        {"keys": "5", "all": ["nothing is running for you"]},
    ]},
    {"id": "sample-files-approvals", "app": "SAMPLE", "tile": "SAMPLE", "rows": ["F-SDK-100", "F-SDK-101"], "steps": [
        {"keys": "f", "all": ["its own folder", "audio", "download", "rename", "delete"]},
        {"keys": "c:230,161 t:zz-no ret", "all": ["wants to make the folder", "deny"]},
        {"keys": "n", "all": ["nothing was changed"], "none": ["made the folder"]},
        {"keys": "c:230,161 t:zz-scn ret y", "all": ["made the folder zz scn"]},
        {"keys": "down down down down down down down down down down c:335,161 t:-b ret", "all": ["wants to rename"]},
        {"keys": "y", "all": ["renamed zz scn to zz scn b"]},
        {"keys": "c:421,161", "all": ["wants to delete"]},
        {"keys": "y", "all": ["deleted zz scn b"]},
    ]},
    {"id": "sample-terminal-pty", "app": "SAMPLE", "tile": "SAMPLE", "rows": ["F-SDK-102", "F-SDK-103"], "steps": [
        {"keys": "t t:ls ret", "all": ["lines that change something wait for your yes", "workspaces", "type a command"]},
        {"keys": "c:1157,757", "all": ["open a full terminal"]},
        {"keys": "y t:echo_$((6*7)) ret", "all": ["full terminal", "42"]},
        {"keys": "c:1210,757", "all": ["the full terminal was closed"]},
    ]},
    {"id": "sample-editor-undo", "app": "SAMPLE", "tile": "SAMPLE", "rows": ["F-SDK-104"], "steps": [
        {"keys": "e", "all": ["undo", "redo", "try the wallpaper picker", "resize the window"]},
        {"keys": "c:400,210 end t:_edited-by-scn", "all": ["edited by scn"]},
        {"keys": "c:66,161", "all": ["resize the window"], "none": ["edited by scn"]},
        {"keys": "c:135,161", "all": ["edited by scn"]},
    ]},
    {"id": "inbox-tasks", "app": "INBOX", "tile": None, "rows": ["F-SDK-2492"], "steps": [
        {"keys": "c:972,41", "wait": 6},
        {"keys": "2", "all": ["no tasks here", "press n to add one"]},
        {"keys": "n t:Buy_milk tab tab right", "all": ["new task", "buy milk", "priority"]},
        {"keys": "c:851,579", "all": ["task added", "pending 1"]},
        {"keys": "c:222,742", "all": ["doing 1"]},
    ]},
    {"id": "store-pages", "app": "STORE", "tile": "STORE", "rows": ["F-SDK-1560", "F-SDK-1561", "F-SDK-7441"], "steps": [
        {"keys": "", "all": ["sort", "group by", "tags", "iyakki app author"]},
        {"keys": "c:190,129 t:k3s", "all": ["k3s build and deploy", "k3s dev best practices"], "none": ["iyakki app author"]},
        {"keys": "backspace backspace backspace esc tab", "all": ["search apps and tools", "get started", "recommended", "this machine no gpu cpu only"]},
        {"keys": "/ t:oll", "all": ["ollama", "2 of 28 shown"], "none": ["node js", "python 3"]},
        {"keys": "c:226,63", "all": ["built in catalog", "daily check for updates", "trust a publisher key"]},
        {"keys": "o", "all": ["no automatic checks"]},
        {"keys": "o", "all": ["updates are looked for once a day"]},
    ]},
    {"id": "sample-notes", "app": "SAMPLE", "tile": "SAMPLE", "rows": ["F-SDK-19"], "steps": [
        {"keys": "", "all": ["new note", "add", "try the wallpaper picker", "resize the window"]},
        {"keys": "tab t:Water_plants ret", "all": ["water plants"]},
        {"keys": "tab down down down ret", "all": ["x water plants"]},
        {"keys": "delete", "all": ["try the wallpaper picker"], "none": ["water plants"]},
    ]},
    {"id": "settings-tree-search", "app": "SETTINGS", "tile": None, "rows": ["F-SDK-461", "F-SDK-584"], "steps": [
        {"keys": "s", "all": ["choose a page on the left", "%d pages" % SETTINGS_PAGES, "account", "this computer", "appearance", "check ups", "last session log"]},
        {"keys": "t:fire", "all": ["firewall", "shared folders", "2 of %d pages" % SETTINGS_PAGES]},
        {"keys": "c:283,96", "all": ["%d pages" % SETTINGS_PAGES, "account"]},
    ]},
    {"id": "chat-try-free-model", "app": "CHAT", "tile": "CHAT", "rows": ["F-SDK-9933"], "steps": [
        {"keys": "", "all": ["no model is set up yet"]},
        {"keys": "c:447,181", "all": ["choose the model for the next message", "try without a key 2 models"]},
    ]},
    {"id": "chat-model-chooser-tree", "app": "CHAT", "tile": "CHAT", "rows": ["F-SDK-5700"], "steps": [
        {"keys": "", "all": ["no model is set up yet"]},
        {"keys": "c:501,729", "all": ["choose the model for the next message", "settings model", "try without a key 2 models", "sign in first 2 models"]},
        {"keys": "down right", "all": ["gateway", "endpoints"]},
        {"keys": "left", "all": ["try without a key 2 models"], "none": ["gateway"]},
        {"keys": "t:cla", "all": ["claude code"], "none": ["gateway"]},
    ]},
]

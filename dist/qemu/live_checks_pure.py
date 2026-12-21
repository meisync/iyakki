"""Pure helpers of the live push checks (session_checks_live_defs.py), kept apart so unit tests can load them without the QEMU driver."""
import re

DIR = "/run/iyakki/live-restart"
_NOTE = re.compile(rb"iyakki-build-note=[A-Za-z0-9-]{18}")


def with_note(data, note):
    """The program bytes with the build note replaced by `note` (18 characters, same length, so the file is still a program). Raises ValueError
    when the program carries no note or the new one has another length."""
    if len(note) != 18:
        raise ValueError("a build note is 18 characters, not %d" % len(note))
    if not _NOTE.search(data):
        raise ValueError("no editable build note in the program")
    return _NOTE.sub(b"iyakki-build-note=" + note.encode(), data, count=1)


def running_build(shas, running):
    """The name of the build whose sha prefix is the running program's, or None. `shas` maps a build name to its 12-character sha prefix."""
    for name, sha in shas.items():
        if sha == running:
            return name
    return None


def watcher_script(d=DIR, polls=6000, step=0.05):
    """A shell script for the guest: watches the live restart state file for `polls` rounds of `step` seconds, prints each new phase with the uptime
    ("12.3 starting"), and the first time the phase is `starting` it puts a dangling link where the health report goes (the new program can then not
    report healthy: `exists()` is false and the report cannot be written through the link) and prints `linked`. Ends when the phase is `rolled-back`."""
    return (
        "D=%s; last=''; linked=0; i=0; while [ $i -lt %d ]; do i=$((i+1)); "
        "p=$(grep -o '\"phase\": *\"[a-z-]*\"' $D/state.json 2>/dev/null | head -1 | sed 's/.*: *\"//; s/\"$//'); "
        "if [ -n \"$p\" ] && [ \"$p\" != \"$last\" ]; then echo \"$(cut -d' ' -f1 /proc/uptime) $p\"; last=$p; "
        "if [ \"$p\" = starting ] && [ $linked = 0 ]; then ln -s /nonexistent/never $D/healthy && echo linked; linked=1; fi; fi; "
        "[ \"$p\" = rolled-back ] && break; sleep %s; done" % (d, polls, step)
    )


def parse_trace(text):
    """The watcher's output as {"phases": [...in order...], "linked": bool}."""
    phases = []
    linked = False
    for line in text.splitlines():
        parts = line.split()
        if line.strip() == "linked":
            linked = True
        elif len(parts) == 2 and parts[1] in ("exec", "starting", "healthy", "rolled-back"):
            phases.append(parts[1])
    return {"phases": phases, "linked": linked}


def rollback_seen(trace):
    """True when the program started (`starting` seen), was kept from reporting healthy (`linked`), and the state later said `rolled-back`."""
    ph = trace["phases"]
    if not trace["linked"] or "starting" not in ph or "rolled-back" not in ph:
        return False
    return ph.index("rolled-back") > ph.index("starting")

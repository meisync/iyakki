#!/usr/bin/env bash
# Shared by the release scripts (source it): the repository root and a disk-backed TMPDIR.
# Tests and QEMU scripts leak temporary directories; on a RAM-backed or small /tmp that runs out of space or inodes
# ("df -i /tmp" full). TMPDIR is therefore a folder on the disk, and old iyakki-* entries are removed at the end.
RELDIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$RELDIR/../.." && pwd)"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if [ -z "${IYAKKI_TMP_SET:-}" ]; then
  export TMPDIR="${IYAKKI_TMPDIR:-$ROOT/target/tmp}"
  mkdir -p "$TMPDIR" 2>/dev/null || { export TMPDIR="$HOME/.cache/iyakki-tmp"; mkdir -p "$TMPDIR"; }
  # 2026-12-15: a gate run on a worktree (`release-green --commit`) put TMPDIR at ~/iyakki-work/green-wt-<rev>/target/tmp: 10 characters longer than the
  # main checkout's, which pushed the Unix socket paths of ~30 tests (the fake Claude and Copilot tool sockets, Chrome's profile socket) over the 108-byte limit
  # (SUN_LEN): they failed with NotFound and "path must be shorter than SUN_LEN" in the gate and passed alone with a short TMPDIR. A long TMPDIR now falls back to a short one.
  if [ -z "${IYAKKI_TMPDIR:-}" ] && [ "${#TMPDIR}" -gt 48 ]; then export TMPDIR="$HOME/.cache/iyakki-tmp"; mkdir -p "$TMPDIR"; fi
  export IYAKKI_TMP_SET=1
fi
# 2026-12-14: TMPDIR is inside the checkout, so a test's temp workspace was found by git as part of the REAL repository (its branches, its
# upstream): the AI IDE's first-open import then ran `git cherry` over thousands of branches and the apps layer stalled for hours. git does not
# search up out of TMPDIR (a test that wants a repository makes its own with `git init`).
case ":${GIT_CEILING_DIRECTORIES:-}:" in *":$TMPDIR:"*) ;; *) export GIT_CEILING_DIRECTORIES="${GIT_CEILING_DIRECTORIES:+$GIT_CEILING_DIRECTORIES:}$TMPDIR" ;; esac
# Disk guard (2026-11-12: a full disk crashed the editor and the agents): incremental compile data grew to hundreds of GB, so the release
# scripts compile without it, and a build refuses to start when the disk holds less than IYAKKI_MIN_FREE_GB (default 40) free.
# 2026-12-18 (KI-42303): where cargo puts the binaries. With CARGO_TARGET_DIR set (a shared build disk) they are NOT under the checkout's target/.
iyakki_target_dir() {
  case "${CARGO_TARGET_DIR:-}" in "") echo "$ROOT/target" ;; /*) echo "$CARGO_TARGET_DIR" ;; *) echo "$ROOT/$CARGO_TARGET_DIR" ;; esac
}
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
iyakki_free_gb() { df -Pk "${1:-$ROOT}" 2>/dev/null | awk 'NR==2 {print int($4/1048576)}'; }
iyakki_require_free_disk() {
  local need="${IYAKKI_MIN_FREE_GB:-40}" have
  have="$(iyakki_free_gb "${1:-$ROOT}")"
  if [ -n "$have" ] && [ "$have" -lt "$need" ]; then
    echo "REFUSED: only ${have} GB free on the disk of ${1:-$ROOT}, at least ${need} GB are needed (remove old target/ folders, images and packs, then retry)" >&2
    return 1
  fi
}
# remove iyakki-* entries older than a day from TMPDIR (and /tmp when it is ours to clean)
iyakki_tmp_clean() {
  find "$TMPDIR" -maxdepth 1 -name 'iyakki-*' -mtime +0 -exec rm -rf {} + 2>/dev/null || true
}
# percent of inodes used on a path ("" when unknown)
inode_pct() { df -i "${1:-/tmp}" 2>/dev/null | tail -n1 | awk '{gsub(/%/, "", $5); print $5}' | tr -dc '0-9'; }

# KI-060: tests must leave nothing behind. A test run gets its OWN folder inside TMPDIR (iyakki_run_tmp_begin), removed whole at the end
# (iyakki_run_tmp_end); the entries "iyakki-*" of the system /tmp are counted before and after, and growth fails the step (a test that
# ignores TMPDIR and writes to /tmp itself). Usage:  iyakki_run_tmp_begin; cargo test ...; iyakki_run_tmp_end   (the end returns 1 on growth)
iyakki_count_sys_tmp() { find "${IYAKKI_SYS_TMP:-/tmp}" -maxdepth 1 -name 'iyakki-*' 2>/dev/null | wc -l; }
iyakki_run_tmp_begin() {
  IYAKKI_TMP_BEFORE="$(iyakki_count_sys_tmp)"
  IYAKKI_RUN_TMP="$(mktemp -d "$TMPDIR/run-XXXXXX")"
  export IYAKKI_RUN_TMP_PREV="$TMPDIR" TMPDIR="$IYAKKI_RUN_TMP"
}
iyakki_run_tmp_end() {
  local left after rc=0
  left="$(find "$IYAKKI_RUN_TMP" -mindepth 1 -maxdepth 1 2>/dev/null | wc -l)"
  rm -rf "$IYAKKI_RUN_TMP"
  export TMPDIR="$IYAKKI_RUN_TMP_PREV"
  after="$(iyakki_count_sys_tmp)"
  echo "test temp folders: $left were left in the run folder (removed); system /tmp iyakki-* entries: $IYAKKI_TMP_BEFORE before, $after after"
  if [ "$after" -gt "$IYAKKI_TMP_BEFORE" ]; then
    echo "FAIL: the tests left $((after - IYAKKI_TMP_BEFORE)) new iyakki-* entries in the system /tmp: they ignore TMPDIR" >&2
    rc=1
  fi
  return $rc
}

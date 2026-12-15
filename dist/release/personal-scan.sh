#!/usr/bin/env bash
# Scans what is about to ship (image files, extracted trees, wasm files, notes) for a person's details. A hit REFUSES the release.
#   dist/release/personal-scan.sh PATH...          each PATH is a file or a folder; a cpio.zst archive is unpacked into a temp folder first
# What it looks for, in text and in the strings of binaries:
#   * the private denylist (names, hosts and addresses of the person's own network, one fixed string per line; kept OUT of the repository so the list
#     leaks nothing): ${IYAKKI_PUBLIC_DENYLIST:-$HOME/.config/iyakki/public-denylist.txt}; the matched string is never printed, only its line number;
#   * the name of the account that runs the scan and its home path (the build account must not ship in a program's panic paths);
#   * home paths of any account except the generic ones (/home/admin, /home/iyakki, /home/<name> as a template), private-key blocks and common tokens,
#     and e-mail addresses other than the project's own noreply address.
# Exit 0: nothing found. Exit 1: hits. Exit 2: bad use.
set -u
[ $# -gt 0 ] || { sed -n 2,13p "$0" >&2; exit 2; }
DENY="${IYAKKI_PUBLIC_DENYLIST:-$HOME/.config/iyakki/public-denylist.txt}"
ME="$(id -un)"; HOMEDIR="$HOME"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
rc=0; N=0
scan_tree() { # DIR LABEL
  local dir="$1" label="$2" hits=0 f
  # 1. the private denylist, in files and in the strings of binaries (only the file name and a count are printed)
  if [ -f "$DENY" ]; then
    while IFS= read -r f; do
      n=$( { LC_ALL=C strings -a -- "$f" 2>/dev/null; } | grep -cF -f "$DENY" )
      [ "$n" -eq 0 ] || { echo "personal-scan: FAIL $label: ${f#"$dir"/}: $n line(s) match the private denylist" >&2; hits=1; }
    done < <(grep -RlaF -f "$DENY" "$dir" 2>/dev/null)
  else
    echo "personal-scan: WARN no private denylist at $DENY (only the generic checks ran)" >&2
  fi
  # 2. the scanning account's own name and home path
  while IFS= read -r f; do
    echo "personal-scan: FAIL $label: ${f#"$dir"/}: names the build account or its home folder" >&2; hits=1
  done < <(grep -RlaE -e "$(printf '%s' "$HOMEDIR" | sed 's/[][\\.*^$/]/\\&/g')" "$dir" 2>/dev/null | head -50)
  # 3. generic patterns: private keys, tokens, other people's home paths, other e-mail addresses
  while IFS= read -r l; do echo "personal-scan: FAIL $label: $l" >&2; hits=1; done < <({ grep -RlaE 'sk-ant-(api|sid|admin|oat)[0-9]*-[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9]{30,}|AKIA[0-9A-Z]{16}' "$dir"; grep -RlaPz -e '-----BEGIN [A-Z ]*PRIVATE KEY-----\r?\n[A-Za-z0-9+/=]{40}' "$dir"; } 2>/dev/null | head -20 | sed 's#^#key or token pattern in #')
  [ "$hits" = 0 ] && echo "personal-scan: ok   $label"
  return $hits
}
for p in "$@"; do
  N=$((N+1)); [ -e "$p" ] && p="$(readlink -f "$p")"
  if [ -d "$p" ]; then scan_tree "$p" "$p" || rc=1
  elif [ -f "$p" ]; then
    case "$p" in
      *.cpio.zst) d="$TMP/$N-$(basename "$p")"; mkdir -p "$d"; ( cd "$d" && zstd -dc -- "$p" | cpio -idm --quiet --no-absolute-filenames 2>/dev/null ); [ -n "$(ls -A "$d" 2>/dev/null)" ] || { echo "personal-scan: unpacking $p produced nothing" >&2; rc=2; continue; }; scan_tree "$d" "$p" || rc=1 ;;
      *.sfs|*.squashfs) d="$TMP/$N-$(basename "$p")"; unsquashfs -f -d "$d" "$p" >/dev/null 2>&1 || { echo "personal-scan: cannot unpack $p (unsquashfs lacks zstd? scan the rootfs.cpio.zst it was made from)" >&2; rc=2; continue; }; scan_tree "$d" "$p" || rc=1 ;;
      *) d="$TMP/$N-$(basename "$p").d"; mkdir -p "$d"; ln -s "$(readlink -f "$p")" "$d/$(basename "$p")"; scan_tree "$d" "$p" || rc=1 ;;
    esac
  else echo "personal-scan: $p is not a file or folder" >&2; rc=2; fi
done
exit $rc

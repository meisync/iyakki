#!/usr/bin/env bash
# gate-mac.sh USER@HOST CARGO_ARGS...   (cwd or $GATE_WT = the worktree)  one gate shard on an Apple Silicon Mac. Like ~/iyakki-work/bin/mcargo (same remote folders,
# so a warm target folder is reused), with the two differences the gate needs:
#   * the remote shell raises its open-file limit (macOS gives 256; the apps tests failed 2,213 times with "Too many open files" on 2026-12-09 without it);
#   * the copy gets a throwaway git repository, as rcargo makes on the Linux host (three iyakki-core tests read git: KI-6342).
# Exit codes: cargo's own; 97 ssh or the folder on the Mac is not reachable; 98 rsync failed; 2 usage. Nothing is killed or removed here.
set -u
HOST="${1:?usage: gate-mac.sh USER@HOST CARGO_ARGS...}"; shift
[ -f "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}" ] && . "${IYAKKI_BUILDHOSTS_ENV:-$HOME/.config/iyakki/buildhosts.env}"
dir="$(cd "${GATE_WT:-$PWD}" && pwd)"
[ -f "$dir/Cargo.toml" ] && [ "$dir" != / ] || { echo "gate-mac: not a worktree: $dir" >&2; exit 2; }
ROOT="${MAC_BUILD_ROOT:-iyakki-work}"; name="$(basename "$dir")"
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=10)
RH="$("${SSH[@]}" "$HOST" 'echo $HOME')" || exit 97
remote="$RH/$ROOT/m-$name"; target="$RH/$ROOT/m-target/$name"
"${SSH[@]}" "$HOST" "mkdir -p '$remote' '$target'" || exit 97
rsync -a --delete -e "ssh -o BatchMode=yes" --exclude target --exclude '/.git' --exclude .kube "$dir"/ "$HOST:$remote/" || exit 98
q="$(printf ' %q' "$@")"
echo "gate-mac: on $HOST" >&2
"${SSH[@]}" "$HOST" "ulimit -n 10240 2>/dev/null || ulimit -n \$(ulimit -Hn) 2>/dev/null; export PATH=\$HOME/.cargo/bin:\$PATH CARGO_TARGET_DIR='$target' CARGO_INCREMENTAL=0; cd '$remote' && { [ -d .git ] || git init -q; git add -A >/dev/null 2>&1; git -c user.name=r -c user.email=r@r commit -qm sync --allow-empty >/dev/null 2>&1; }; cargo$q"

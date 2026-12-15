#!/bin/sh
# IYAKKI installer: downloads the image of your platform from the release, checks it, and calls iyakki-usbwrite to write it to a disk.
#
#   sh install.sh [--no-verify] PLATFORM [VERSION]       PLATFORM is x86_64, pi5 or kv260; VERSION defaults to the one stamped into this file
#                                          runs on Linux x86-64 and on macOS (Apple Silicon or Intel): it picks the writer of the system it runs on
#
# What it does, in order: downloads SHA256SUMS and SHA256SUMS.sig; checks the signature BY DEFAULT with the release public key carried in
# this script (see below; `--no-verify` skips it, loudly); downloads the image (or its parts) and checks every sum; joins the parts; runs `iyakki-usbwrite list` and shows it; asks YOU to
# type the disk name; runs `iyakki-usbwrite write IMAGE DISK`, which asks you again to type the device name and has no yes flag.
# This script never skips that question and never passes a disk it was not given by you. It erases the disk you name.
#
# On a terminal (stdin and stdout are a terminal, TERM is not dumb) it shows a cursor menu instead of asking you to type the disk in a
# list: Up/Down (also j/k, Ctrl-N/Ctrl-P) move, Enter chooses, r looks again for disks, q or Esc stops with nothing written. Then a
# confirmation screen shows the image, the disk, what will be erased and the platform; its default is Cancel. After "Erase this disk and
# write the image" the writer runs and STILL asks you to type the disk name: the menu never answers for you. During the download and the
# write a progress bar is drawn (the writer sends it PROGRESS lines on a private pipe; the writer's own messages stay on your terminal).
# Without a terminal (a pipe, a script, TERM=dumb, or IYAKKI_PLAIN=1) it behaves as before: a list, then you type the disk name.
# NO_COLOR=1 draws no colour or reverse video (the chosen line is marked with ">").
#
# Needs: curl, sha256sum, and for the signature check openssl 3 and xxd. Run it as yourself; it asks for sudo only to write the disk.
# Do not pipe it into sh: it reads your answers from the keyboard.
#
# Settings (environment):
#   IYAKKI_RELEASE_BASE  where the release folders are. Each release is BASE/vVERSION/FILE. OPEN QUESTION (owner): the final address of the
#                        public repository is not decided; the default below is a placeholder to be confirmed before the release.
#   IYAKKI_PUBKEY        file with the 64-hex public key of the release signature (lines starting with # ignored). Overrides the key
#                        carried in this script (DEFAULT_PUBKEY, the same key as legal/downloads-manifest.pub in the source).
#   IYAKKI_NO_VERIFY     1 = the same as --no-verify: do not check the signature of SHA256SUMS (the sums are still checked, but they only show the
#                        download is complete: not who made SHA256SUMS). Say it knowingly.
#   IYAKKI_WORKDIR       where files are downloaded (default ./iyakki-download-VERSION); needs room for the image (several GB)
#   IYAKKI_USBWRITE      path of iyakki-usbwrite (default: the one on PATH, else downloaded from the release)
#   IYAKKI_SUDO          "none" to never use sudo (default: sudo when you are not root and it exists)
set -eu
RELEASE_BASE="${IYAKKI_RELEASE_BASE:-https://github.com/meisync/iyakki/releases/download}"
DEFAULT_VERSION="@VERSION@"
# The public key (64 hex characters) that signs SHA256SUMS of every release. It is public: it equals legal/downloads-manifest.pub in the source
# (a test keeps the two the same). SHA-256 of this text: 0676f2f006d0129f1918a574c9ee40fc2586d68ed3e17794828f763bef312e74
DEFAULT_PUBKEY="5eb1dfe1d8eeb40b2b1aace60ce6272700b391c8a942ab13c47f12c506c2972d"

die() { echo "install.sh: $*" >&2; exit 1; }
NOVERIFY="${IYAKKI_NO_VERIFY:-0}"
_n=$#
while [ "$_n" -gt 0 ]; do
  _a="$1"; shift; _n=$((_n - 1))
  case "$_a" in --no-verify) NOVERIFY=1 ;; *) set -- "$@" "$_a" ;; esac
done
PLATFORM="${1:-}"; VERSION="${2:-$DEFAULT_VERSION}"
case "$PLATFORM" in
  x86_64) NAME="x86_64-lean" ;; pi5) NAME="pi5" ;; kv260) NAME="kv260" ;;
  *) echo "usage: sh install.sh PLATFORM [VERSION]   (PLATFORM: x86_64, pi5 or kv260)" >&2; exit 2 ;;
esac
UNSTAMPED="@""VERSION@"   # written split so the staging tool does not stamp this one
case "$VERSION" in "$UNSTAMPED"|"") die "no version: give it as the second word (for example 0.1.0-alpha.14)" ;; esac
case "$VERSION" in *[!A-Za-z0-9.+-]*) die "odd characters in the version" ;; esac
command -v curl >/dev/null 2>&1 || die "missing tool: curl"
# the system this runs on (IYAKKI_UNAME_S and IYAKKI_UNAME_M are for the tests): picks the writer, the checksum tool and the example disk name
OS="${IYAKKI_UNAME_S:-$(uname -s)}"; ARCH="${IYAKKI_UNAME_M:-$(uname -m)}"
# a Mac has `shasum -a 256`, not `sha256sum`; both read a sums file with -c (always given as a file: the sha256sum on macOS refuses -c without one)
if [ "${IYAKKI_FORCE_SHASUM:-0}" = 1 ] || ! command -v sha256sum >/dev/null 2>&1; then
  command -v shasum >/dev/null 2>&1 || die "missing tool: sha256sum (on a Mac: shasum)"
  sha256_c() { shasum -a 256 -c "$@"; }
  sha256_of() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  sha256_c() { sha256sum -c "$@"; }
  sha256_of() { sha256sum "$1" | cut -d' ' -f1; }
fi

# --- terminal menu, confirmation and progress bar (only when stdin and stdout are a terminal; POSIX sh, BSD and GNU tools) -------------
TUI=0
if [ -t 0 ] && [ -t 1 ] && [ "${IYAKKI_PLAIN:-0}" != 1 ] && [ -n "${TERM:-}" ] && [ "${TERM:-}" != dumb ]; then TUI=1; fi
ESC="$(printf '\033')"; NL="$(printf '\nx')"; NL="${NL%x}"; CR="$(printf '\rx')"; CR="${CR%x}"
CTRL_N="$(printf '\016')"; CTRL_P="$(printf '\020')"
COLS=80; REV=""; NORM=""; GREEN=""; RED=""
if [ "$TUI" = 1 ]; then
  c="$(tput cols 2>/dev/null || true)"; case "$c" in ""|*[!0-9]*) ;; *) [ "$c" -ge 40 ] && COLS="$c" ;; esac
  if [ -z "${NO_COLOR:-}" ] && command -v tput >/dev/null 2>&1; then
    REV="$(tput rev 2>/dev/null || true)"; NORM="$(tput sgr0 2>/dev/null || true)"
    GREEN="$(tput setaf 2 2>/dev/null || true)"; RED="$(tput setaf 1 2>/dev/null || true)"
    [ -n "$NORM" ] || { REV=""; GREEN=""; RED=""; }
  fi
fi
STTY_SAVED=""; CURSOR_HIDDEN=0; READER_PID=""; PT=""; FRAME_N=0
tui_restore() {
  if [ -n "$STTY_SAVED" ]; then stty "$STTY_SAVED" 2>/dev/null || stty sane 2>/dev/null || true; STTY_SAVED=""; fi
  if [ "$CURSOR_HIDDEN" = 1 ]; then printf '%s[?25h' "$ESC"; CURSOR_HIDDEN=0; fi
}
cleanup() {
  tui_restore
  if [ -n "$READER_PID" ]; then kill "$READER_PID" 2>/dev/null || true; READER_PID=""; fi
  if [ -n "$PT" ]; then rm -rf "$PT"; PT=""; fi
}
trap cleanup EXIT
trap 'cleanup; exit 130' INT
trap 'cleanup; exit 143' TERM
trap 'cleanup; exit 129' HUP
fit() { printf '%s' "$1" | cut -c1-$((COLS - 4)); }
rep() { # rep CHAR N
  [ "$2" -gt 0 ] || return 0
  printf "%${2}s" '' | tr ' ' "$1"
}
tui_raw() { [ -n "$STTY_SAVED" ] || STTY_SAVED="$(stty -g)"; stty -icanon -echo min 1 time 0; if [ "$CURSOR_HIDDEN" = 0 ]; then printf '%s[?25l' "$ESC"; CURSOR_HIDDEN=1; fi; }
# tui_key: waits for one key and sets KEY to up, down, enter, quit, refresh, other or eof
tui_key() {
  k="$(dd bs=1 count=1 2>/dev/null; echo x)"; k="${k%x}"
  case "$k" in
    "") KEY=eof ;;
    "$ESC")
      stty min 0 time 1
      r="$(dd bs=1 count=2 2>/dev/null; echo x)"; r="${r%x}"
      case "$r" in
        "[A"|"OA") KEY=up ;; "[B"|"OB") KEY=down ;; "") KEY=quit ;;
        "["[0-9\;]*) # a longer sequence (Home, Delete, Ctrl-arrows): read to its final byte and ignore it
          n=0; while [ "$n" -lt 8 ]; do n=$((n + 1)); r="$(dd bs=1 count=1 2>/dev/null; echo x)"; r="${r%x}"; case "$r" in ""|[@-~]) break ;; esac; done
          KEY=other ;;
        *) KEY=other ;;
      esac
      stty min 1 time 0 ;;
    "$NL"|"$CR") KEY=enter ;;
    j|J|"$CTRL_N") KEY=down ;; k|K|"$CTRL_P") KEY=up ;;
    r|R) KEY=refresh ;; q|Q) KEY=quit ;;
    *) KEY=other ;;
  esac
}
# tui_draw: one frame = HDR lines, ITEMS lines (SEL is highlighted), FOOT; redraws over the last frame without clearing the screen first
tui_draw() {
  if [ "$FRAME_N" -gt 0 ]; then printf '%s[%dA' "$ESC" "$FRAME_N"; fi
  n=0
  if [ -n "$HDR" ]; then printf '%s\n' "$HDR" | while IFS= read -r l; do printf '\r%s%s[K\n' "$l" "$ESC"; done; n=$(printf '%s\n' "$HDR" | wc -l | tr -d ' '); fi
  FRAME_N=$n
  if [ -n "$ITEMS" ]; then
    printf '%s\n' "$ITEMS" | { i=0; while IFS= read -r l; do
      i=$((i + 1)); l="$(fit "$l")"
      if [ "$i" = "$SEL" ]; then printf '\r%s> %s%s%s[K\n' "$REV" "$l" "$NORM" "$ESC"; else printf '\r  %s%s[K\n' "$l" "$ESC"; fi
    done; }
    FRAME_N=$((FRAME_N + $(printf '%s\n' "$ITEMS" | wc -l | tr -d ' ')))
  fi
  if [ -n "$FOOT" ]; then printf '%s\n' "$FOOT" | while IFS= read -r l; do printf '\r%s%s[K\n' "$(fit "$l")" "$ESC"; done; FRAME_N=$((FRAME_N + $(printf '%s\n' "$FOOT" | wc -l | tr -d ' '))); fi
  printf '%s[J' "$ESC"
}
# tui_menu: runs one menu to a key that ends it; RESULT is select, refresh or quit, and SEL the highlighted item
tui_menu() {
  NITEMS=0; [ -z "$ITEMS" ] || NITEMS="$(printf '%s\n' "$ITEMS" | wc -l | tr -d ' ')"
  [ "$SEL" -le "$NITEMS" ] || SEL=1
  FRAME_N=0; tui_raw; tui_draw
  while :; do
    tui_key
    case "$KEY" in
      up) [ "$NITEMS" -gt 0 ] && [ "$SEL" -gt 1 ] && SEL=$((SEL - 1)); tui_draw ;;
      down) [ "$NITEMS" -gt 0 ] && [ "$SEL" -lt "$NITEMS" ] && SEL=$((SEL + 1)); tui_draw ;;
      enter) if [ "$NITEMS" -gt 0 ]; then RESULT=select; break; fi ;;
      refresh) RESULT=refresh; break ;;
      quit|eof) RESULT=quit; break ;;
      *) ;;
    esac
  done
  tui_restore
}
# tui_clear_frame: wipe the frame that was just drawn, so the next screen starts in its place
tui_clear_frame() { if [ "$FRAME_N" -gt 0 ]; then printf '%s[%dA%s[J' "$ESC" "$FRAME_N" "$ESC"; fi; FRAME_N=0; }
human_bytes() { awk -v b="$1" 'BEGIN { if (b >= 1073741824) printf "%.1f GiB", b / 1073741824; else if (b >= 1048576) printf "%.1f MiB", b / 1048576; else printf "%d bytes", b }'; }
pad() { PADTXT="$1" awk -v w="$2" 'BEGIN { s = ENVIRON["PADTXT"]; printf "%-" w "s", substr(s, 1, w) }'; }
# tui_disk_flow: the disk menu, then the confirmation; sets DISK, or stops with nothing written
tui_disk_flow() {
  SEL=1
  while :; do
    LISTOUT="$($SUDO "$UW" list)" || die "the disk list failed"
    DISKS="$(printf '%s\n' "$LISTOUT" | grep -v '^not offered:' | grep -v '^no removable USB disk' | grep -v '^$' || true)"
    NOTES="$(printf '%s\n' "$LISTOUT" | grep '^not offered:' | head -4 || true)"
    HDR="IYAKKI: choose the disk to ERASE and write $IMAGE to"
    ITEMS="$DISKS"
    if [ -n "$DISKS" ]; then FOOT="Up/Down move, Enter chooses, r looks again, q or Esc stops"
    else FOOT="No removable USB disk that may be written was found.
Plug the stick in, then press r to look again, or q to stop."; fi
    [ -z "$NOTES" ] || FOOT="$FOOT
$NOTES"
    tui_menu
    tui_clear_frame
    case "$RESULT" in refresh) SEL=1; continue ;; quit) die "stopped by you: nothing was written" ;; esac
    break
  done
  CHOSEN="$(printf '%s\n' "$DISKS" | sed -n "${SEL}p")"
  NODE="$(printf '%s' "$CHOSEN" | awk -F'  ' '{ print $1 }')"; DISK="${NODE##*/}"
  case "$DISK" in ""|*[!A-Za-z0-9/_-]*) die "that is not a disk name: nothing was written" ;; esac
  DSIZE="$(printf '%s' "$CHOSEN" | awk -F'  ' '{ print $2 }')"; DMODEL="$(printf '%s' "$CHOSEN" | awk -F'  ' '{ print $3 }')"
  DPARTS="$(printf '%s' "$CHOSEN" | sed -n 's/.*(\(.*\))$/\1/p')"
  ISIZE="$(human_bytes "$(wc -c < "$IMAGE" | tr -d ' ')")"
  W=$((COLS - 4)); [ "$W" -le 76 ] || W=76
  bl() { printf '| %s |\n' "$(pad "$1" $((W - 4)))"; }
  rule="+$(rep - $((W - 2)))+"
  HDR="$rule
$(bl "Erase a disk and write IYAKKI")
$(bl "")
$(bl "Image     $IMAGE")
$(bl "          $ISIZE (compressed; the writer shows the written size)")
$(bl "Disk      $NODE   $DSIZE   $DMODEL")
$(bl "Erased    EVERYTHING on this disk, including: ${DPARTS:-no partitions}")
$(bl "Platform  $PLATFORM ($OS $ARCH)")
$(bl "")
$(bl "Next the writer asks you to type the disk name.")
$(bl "Nothing is erased before you do.")
$rule"
  ITEMS="Cancel
Erase this disk and write the image"
  FOOT="Up/Down move, Enter chooses, q or Esc cancels"
  SEL=1; tui_menu
  [ "$RESULT" = select ] && [ "$SEL" = 2 ] || die "cancelled: nothing was written"
}
# the progress bar: a reader process draws it from the PROGRESS lines the writer sends on a private pipe
tui_reader() { # reads the PROGRESS lines from descriptor 4, draws, writes the outcome into $RESULTFILE
  TICK=""
  trap 'if [ -n "$TICK" ]; then kill "$TICK" 2>/dev/null; fi' EXIT
  trap 'exit 0' TERM
  PH=""; T0=0
  set -f
  stop_tick() { if [ -n "$TICK" ]; then kill "$TICK" 2>/dev/null || true; wait "$TICK" 2>/dev/null || true; TICK=""; fi; }
  clearline() { printf '\r%s[K' "$ESC"; }
  while IFS= read -r line <&4; do
    set -- $line
    case "$1" in
      END) stop_tick; clearline; exit 0 ;;
      PROGRESS)
        stop_tick
        ph="${2:-}"; pct="${3:-0}"; done_b="${4:-0}"; tot="${5:-0}"
        case "$ph" in
          write|readback)
            if [ "$ph" != "$PH" ]; then PH="$ph"; T0="$(date +%s)"; fi
            now="$(date +%s)"; el=$((now - T0)); rate=0; eta=""
            if [ "$el" -ge 1 ] && [ "$done_b" -gt 0 ]; then rate=$((done_b / el)); [ "$rate" -le 0 ] || eta="  ETA $(( (tot - done_b) / rate ))s"; fi
            sfx="$pct%  $ph  $((done_b / 1048576)) MiB / $((tot / 1048576)) MiB  $((rate / 1048576)) MiB/s$eta"
            bw=$((COLS - ${#sfx} - 6)); [ "$bw" -le 30 ] || bw=30; [ "$bw" -ge 8 ] || bw=8
            f=$((bw * pct / 100))
            printf '\r[%s%s] %s%s[K' "$(rep '#' "$f")" "$(rep '-' $((bw - f)))" "$(printf '%s' "$sfx" | cut -c1-$((COLS - bw - 4)))" "$ESC" ;;
          flush)
            PH=flush; T0="$(date +%s)"
            ( i=0; while :; do
                case $((i % 4)) in 0) sp='|' ;; 1) sp='/' ;; 2) sp='-' ;; *) sp='\' ;; esac
                printf '\r%s flushing to the stick, do not unplug  (%ss)%s[K' "$sp" "$(( $(date +%s) - T0 ))" "$ESC"
                i=$((i + 1)); sleep 1
              done ) &
            TICK=$! ;;
          verified)
            clearline; printf '%sverified: the stick matches the image%s\n' "$GREEN" "$NORM"; echo verified > "$RESULTFILE" ;;
          failed)
            shift 5 2>/dev/null || true
            clearline; printf '%sFAILED: %s%s\n' "$RED" "$*" "$NORM"; echo failed > "$RESULTFILE" ;;
        esac ;;
    esac
  done
}
writer_has_progress() { "$UW" 2>&1 | grep -q -- '--progress-file'; }
run_writer_with_bar() {
  PT="$(mktemp -d "${TMPDIR:-/tmp}/iyakki-prog-XXXXXX")"; mkfifo "$PT/p"; : > "$PT/result"
  RESULTFILE="$PT/result"
  exec 4<>"$PT/p"
  tui_reader </dev/null &
  READER_PID=$!
  rc=0
  $SUDO "$UW" write "$IMAGE" "$DISK" --progress-file "$PT/p" --quiet-progress 4>&- || rc=$?
  echo END >&4
  wait "$READER_PID" 2>/dev/null || true; READER_PID=""
  exec 4>&-
  res="$(cat "$PT/result")"
  if [ "$rc" = 0 ] && [ "$res" != verified ]; then echo "install.sh: the writer ended without reporting a verified stick: do not use the stick unless the writer said so above" >&2; rc=1; fi
  if [ "$rc" != 0 ] && [ -z "$res" ]; then echo "install.sh: the writer stopped (exit code $rc); see its message above" >&2; fi
  return "$rc"
}

URL="$RELEASE_BASE/v$VERSION"
IMAGE="iyakki-$VERSION-$NAME.img.zst"
WORK="${IYAKKI_WORKDIR:-./iyakki-download-$VERSION}"
mkdir -p "$WORK"; cd "$WORK"
DL_N=0; DL_M=2
# get NAME [big]: on a terminal the line says which file of how many and the big files show curl's progress bar; otherwise the plain line
get() {
  DL_N=$((DL_N + 1))
  if [ "$TUI" = 1 ]; then
    echo "downloading $1 ($DL_N of $DL_M)"
    if [ "${2:-}" = big ]; then CURLQ="-#"; else CURLQ="-sS"; fi
    curl -fL $CURLQ --retry 3 -o "$1" "$URL/$1" || die "could not download $URL/$1"
  else
    echo "downloading $1"; curl -fsSL --retry 3 -o "$1" "$URL/$1" || die "could not download $URL/$1"
  fi
}
# the writer is looked for before anything big is downloaded, so a system without one stops early
UW="${IYAKKI_USBWRITE:-}"
[ -n "$UW" ] || UW="$(command -v iyakki-usbwrite || true)"
UWF=""
if [ -z "$UW" ]; then
  case "$OS/$ARCH" in
    Linux/x86_64|Linux/amd64) UWF="iyakki-usbwrite-$VERSION-linux-x86_64" ;;
    Darwin/*) UWF="iyakki-usbwrite-$VERSION-macos-universal" ;;
    *) die "no iyakki-usbwrite for this system ($OS $ARCH): the release has one for Linux x86-64 and one for macOS; on another system write the image by hand (see the release notes)" ;;
  esac
  DL_M=$((DL_M + 1))
fi
count_words() { echo $#; }

get SHA256SUMS
get SHA256SUMS.sig

# --- signature ---------------------------------------------------------------------------------------------------------------
if [ "$NOVERIFY" = 1 ]; then
  echo "WARNING: the signature of SHA256SUMS is NOT being checked (--no-verify). The sums below only show that the download is complete and"
  echo "         matches SHA256SUMS; they do NOT show who made SHA256SUMS. Only go on if you got this script and the release from a place you trust."
else
  PUBF="${IYAKKI_PUBKEY:-}"
  PUBSRC="the key in $PUBF"
  PUB=""
  if [ -n "$PUBF" ]; then
    [ -s "$PUBF" ] || die "the public key file is missing or empty: $PUBF"
    PUB="$(grep -v '^[[:space:]]*#' "$PUBF" | tr -d ' \t\r\n' | head -c 64)"
  else
    PUB="$DEFAULT_PUBKEY"; PUBSRC="the IYAKKI release key carried in this script"
  fi
  OSSL="${IYAKKI_OPENSSL:-openssl}"
  command -v "$OSSL" >/dev/null 2>&1 && command -v xxd >/dev/null 2>&1 || die "openssl and xxd are needed to check the signature: install them, or run again with --no-verify to go on WITHOUT checking who signed SHA256SUMS"
  # a Mac's own openssl (LibreSSL) cannot verify a raw Ed25519 signature: say that, instead of calling a good signature wrong
  "$OSSL" pkeyutl -help 2>&1 | grep -q -- '-rawin' || die "this openssl cannot verify the Ed25519 signature (the one macOS ships cannot): install OpenSSL 3 (brew install openssl) and run again with IYAKKI_OPENSSL=/path/to/openssl (on Apple Silicon: /opt/homebrew/opt/openssl/bin/openssl), or run again with --no-verify to go on WITHOUT checking who signed SHA256SUMS (the sums are still checked)"
  SIG="$(tr -d ' \t\r\n' < SHA256SUMS.sig)"
  case "$PUB$SIG" in *[!0-9a-f]*) die "the public key or the signature is not hex" ;; esac
  [ "${#PUB}" = 64 ] && [ "${#SIG}" = 128 ] || die "the public key or the signature has the wrong length"
  T="$(mktemp -d "${TMPDIR:-/tmp}/iyakki-inst-XXXXXX")"
  { printf '302a300506032b6570032100'; printf '%s' "$PUB"; } | xxd -r -p > "$T/p.der"
  printf '%s' "$SIG" | xxd -r -p > "$T/s.bin"
  if "$OSSL" pkeyutl -verify -pubin -inkey "$T/p.der" -keyform DER -rawin -in SHA256SUMS -sigfile "$T/s.bin" >/dev/null 2>&1; then
    rm -rf "$T"; echo "signature ok (SHA256SUMS signed by $PUBSRC)"
  else
    rm -rf "$T"; die "the signature of SHA256SUMS does NOT match the public key: stopping, nothing was written"
  fi
fi

# --- download and check ------------------------------------------------------------------------------------------------------
# the files to fetch: the image, or its parts when it was split
FILES="$(awk -v img="$IMAGE" '$2 == img || index($2, img ".part-") == 1 { print $2 }' SHA256SUMS)"
[ -n "$FILES" ] || die "SHA256SUMS lists no $IMAGE: is the version right?"
# shellcheck disable=SC2086
DL_M=$((DL_M + $(count_words $FILES)))
case "$FILES" in *.part-*) DL_M=$((DL_M + 1)) ;; esac
for f in $FILES; do get "$f" big; done
awk -v img="$IMAGE" '$2 == img || index($2, img ".part-") == 1' SHA256SUMS > "check.sums"
sha256_c check.sums || die "a download does not match SHA256SUMS: stopping, nothing was written"
case "$FILES" in
  *.part-*)
    echo "joining the parts"
    # shellcheck disable=SC2086
    cat $FILES > "$IMAGE"
    if get SHA256SUMS-joined 2>/dev/null; then
      want="$(awk -v img="$IMAGE" '$2 == img { print $1 }' SHA256SUMS-joined)"
      have="$(sha256_of "$IMAGE")"
      [ -n "$want" ] && [ "$want" = "$have" ] || die "the joined image does not match SHA256SUMS-joined: stopping"
      echo "joined image ok"
    else
      die "SHA256SUMS-joined is missing: the joined image cannot be checked, stopping"
    fi
    # shellcheck disable=SC2086
    rm -f $FILES ;;
esac

# --- the writer ---------------------------------------------------------------------------------------------------------------
if [ -z "$UW" ]; then
  get "$UWF" big
  grep "  $UWF\$" SHA256SUMS > writer.sums || die "SHA256SUMS lists no $UWF"
  sha256_c writer.sums || die "iyakki-usbwrite does not match SHA256SUMS"
  chmod +x "$UWF"; UW="./$UWF"
  # curl leaves no quarantine mark, so macOS asks nothing; clearing it costs nothing if a browser put one there
  if [ "$OS" = Darwin ]; then xattr -d com.apple.quarantine "$UWF" 2>/dev/null || true; fi
fi
SUDO=""
if [ "${IYAKKI_SUDO:-auto}" != none ] && [ "$(id -u)" != 0 ] && command -v sudo >/dev/null 2>&1; then SUDO="sudo"; fi

if [ "$TUI" = 1 ]; then
  tui_disk_flow
  # the menu only chose the disk: the writer shows what it will erase and asks you to type the disk name, and nothing is erased before
  if writer_has_progress; then run_writer_with_bar; exit $?; fi
  exec $SUDO "$UW" write "$IMAGE" "$DISK"
fi
echo
echo "Disks that may be written (the writer lists only removable USB disks, and says why it leaves out the others):"
$SUDO "$UW" list || die "the disk list failed"
echo
EXDISK=sdb; [ "$OS" != Darwin ] || EXDISK=disk4
printf 'Type the name of the disk to ERASE and write %s to (for example %s), or press Enter to stop: ' "$IMAGE" "$EXDISK"
read -r DISK || DISK=""
[ -n "$DISK" ] || die "no disk named: nothing was written"
case "$DISK" in *[!A-Za-z0-9/_-]*) die "that is not a disk name: nothing was written" ;; esac
# the writer shows what it will erase and asks you to type the name again; this script never answers for you
exec $SUDO "$UW" write "$IMAGE" "$DISK"

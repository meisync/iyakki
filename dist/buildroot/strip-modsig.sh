#!/bin/sh
# Remove the appended signature of kernel modules (the kernel's `sign-file` format: module bytes, a 12-byte trailer whose last four bytes are the
# signature length (big endian), the marker "~Module signature appended~\n"). A module whose bytes were changed after it was signed (the path scrub of
# post-build does that) carries a signature that no longer matches: Secure Boot then refuses it ("Key was rejected by service", found 2026-11-26 on a
# Lenovo Legion Pro 5 with nvidia.ko). Without the old signature the repack signs the module again.
#   strip-modsig.sh FILE.ko...     files with no signature are left as they are
set -eu
[ "$#" -ge 1 ] || { echo "usage: strip-modsig.sh FILE.ko..." >&2; exit 2; }
perl -e '
  for my $f (@ARGV) {
    open(my $h, "+<", $f) or next; binmode $h;
    my $sz = -s $h; next if $sz < 40;
    seek $h, $sz - 28, 0; read $h, my $m, 28;
    if ($m eq "~Module signature appended~\n") {
      seek $h, $sz - 28 - 4, 0; read $h, my $l, 4;
      my $new = $sz - 28 - 12 - unpack("N", $l);
      truncate $h, $new if $new > 0 && $new < $sz;
    }
    close $h;
  }' -- "$@"

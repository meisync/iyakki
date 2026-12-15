#!/usr/bin/env bash
# Lists the alpha.17/* and release/* branches that are not in HEAD and fails when one has no line in docs/development/BRANCH-TRACKER.md.
# Run from the repository root on the integration branch. Exit 0: every unmerged branch is tracked.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 2
bad=0
for b in $(git for-each-ref --format='%(refname:short)' 'refs/heads/alpha.17/*' 'refs/heads/release/*'); do
  n=$(git rev-list --count HEAD.."$b" 2>/dev/null || echo 0)
  [ "$n" = "0" ] && continue
  if grep -q "| $b |" docs/development/BRANCH-TRACKER.md; then
    echo "tracked   $n  $b"
  else
    echo "MISSING   $n  $b  (no line in docs/development/BRANCH-TRACKER.md)"; bad=1
  fi
done
exit $bad

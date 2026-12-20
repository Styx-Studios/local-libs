#!/usr/bin/env bash
# check-hashes.sh - every HASHES.<crate> and HASHES.asset-<asset> matches the files it describes
# (crates/<crate>, assets/<asset>). The manifests are written by `sync.ps1 -Mode hashes` (or a push); a source edited
# without it would reach the apps unannounced. Lines are compared as a set (sync.ps1 writes them in this same ordinal order).
set -u
cd "$(dirname "$0")/.."
fail=0
for manifest in HASHES.*; do
  name=${manifest#HASHES.}
  case $name in asset-*) dir=assets/${name#asset-} ;; *) dir=crates/$name ;; esac
  if [ ! -d "$dir" ]; then echo "::error::$manifest describes $dir, which is not here"; fail=1; continue; fi
  now=$(cd "$dir" && find . -type f | sed 's#^\./##' | while IFS= read -r f; do
    printf '%s %s %s\n' "$f" "$(wc -c <"$f" | tr -d ' ')" "$(sha256sum -- "$f" | cut -c1-64 | tr a-f A-F)"
  done | LC_ALL=C sort)
  # the manifest has no final newline (an empty line, a final newline included, does not count)
  was=$( (cat "$manifest"; echo) | tr -d '\r' | grep -v '^$' | LC_ALL=C sort)
  case $name in asset-*) how="-Asset ${name#asset-}" ;; *) how="-Crate $name" ;; esac
  if [ "$now" = "$was" ]; then echo "ok: $manifest"; else
    echo "::error::$manifest does not match $dir: run scripts/sync.ps1 $how -Mode hashes and commit the manifest"
    diff <(echo "$was") <(echo "$now") | head -n 10
    fail=1
  fi
done
for dir in crates/*/; do
  name=$(basename "$dir")
  [ -f "HASHES.$name" ] || { echo "::error::crates/$name has no HASHES.$name"; fail=1; }
done
exit $fail

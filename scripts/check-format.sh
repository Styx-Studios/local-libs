#!/usr/bin/env bash
# check-format.sh - every .rs file under crates/ is formatted with this repository's rustfmt.toml.
# Checked here, on the source, and not in the template: the apps' copies are byte for byte this code
# (check-mirror.sh), and the template only has the crates it already mirrors. The files are found on disk, so a new
# crate is covered from its first file, with no list to keep, and so is a file only `include!` reaches, which
# `cargo fmt` never sees. Generated tables carry #[rustfmt::skip], written by their generator.
# To fix: rustfmt --edition 2024 <file>, then sync.ps1 for the crate. Never `cargo fmt --all` in an app.
set -euo pipefail
cd "$(dirname "$0")/.."
# The crates inherit the edition from the craft-libs workspace of the apps, which is not here.
fmt=(rustfmt --edition 2024 --config-path rustfmt.toml --check)
rustfmt --version
files=()
while IFS= read -r -d '' f; do files+=("$f"); done < <(find crates -type f -name '*.rs' -print0 | LC_ALL=C sort -z)
if [ ${#files[@]} -eq 0 ]; then echo "::error::no .rs file under crates/: nothing was checked"; exit 1; fi
if "${fmt[@]}" "${files[@]}"; then echo "ok: ${#files[@]} files"; exit 0; fi
# (rustfmt also reads a file's modules, so the same difference can come up twice above)
echo "::error::crates/ is not formatted (differences above): rustfmt --edition 2024 <file>, then scripts/sync.ps1 for the crate"
exit 1

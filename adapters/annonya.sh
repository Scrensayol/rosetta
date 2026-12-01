#!/bin/sh
# AnnonyA (https://github.com/AnnonyA/Luau-decompiler) as a Rosetta decompiler: its CLI with
# default options, the way its own Rosetta runner calls it. ANNONYA_DIR is a built checkout
# (npm ci && npm run build). A failed decompile exits nonzero, which Rosetta counts as a failure.
# The first line names the time it decompiled at, so it's dropped: two decompiles of the same
# bytecode would never match otherwise.
set -eu
unset LUAU_DECOMPILE_OPTS
out=$(mktemp)
trap 'rm -f "$out"' EXIT
node "${ANNONYA_DIR:-$HOME/Documents/rosetta-candidates/annonya}/dist/cli.js" decompile "$1" >"$out"
sed '1{/^-- \[\[ annonya\.github\.io \]\].*decompiled at/d}' "$out"

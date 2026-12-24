#!/bin/sh
# Compare this version with the Python one on the given sources.
#   tests/compare.sh NAME source-arguments...
# RTLGRAPH_PY: folder of the Python repo (default ../rtl_graph); RTLGRAPH_BIN: program.
here=$(cd "$(dirname "$0")" && pwd)
name=$1; shift
py=${RTLGRAPH_PY:-$here/../../rtl_graph}
bin=${RTLGRAPH_BIN:-$here/../target/release/rtlgraph}
tmp=$(mktemp -d)
python3 "$here/pydump.py" "$py" "$@" >"$tmp/py" 2>"$tmp/pyerr" || { echo "$name: python failed"; cat "$tmp/pyerr"; }
"$bin" --headless --dump-all --warnings "$@" >"$tmp/out" 2>"$tmp/err"
# warnings go to stderr after the one-line summary
{ sed 1d "$tmp/err"; cat "$tmp/out"; } >"$tmp/rs"
lines=$(wc -l <"$tmp/py")
if cmp -s "$tmp/py" "$tmp/rs" || python3 "$here/same.py" "$tmp/py" "$tmp/rs"; then
    echo "same  $name ($lines lines)"
    rm -r "$tmp"
else
    echo "DIFF  $name ($lines lines): $(diff "$tmp/py" "$tmp/rs" | grep -c '^[<>]') differing"
    diff "$tmp/py" "$tmp/rs" | head -${SHOW:-12}
    echo "      files kept in $tmp"
    exit 1
fi

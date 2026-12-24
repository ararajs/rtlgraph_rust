#!/bin/sh
# Repeated loads of four designs; fails if memory keeps growing.
#   tests/memory.sh FOLDER     (FOLDER is filled with the benchmark designs if empty)
cd "$(dirname "$0")/.." || exit 1
dir=${1:-target/bench}
[ -f "$dir/rtl/rtl.f" ] || python3 tests/make_bench.py "$dir" 12 || exit 1
head -400 "$dir/rtl/rtl.f" >"$dir/rtl/part.f"
head -100 "$dir/rtl/rtl.f" >"$dir/rtl/small.f"
cargo build --release -p rtlgraph-core --example reload || exit 1
run=target/release/examples/reload
$run "small example" 2000 -f examples/files.f >"$dir/1.txt" 2>&1 & a=$!
$run "RTL, 400 files" 240 -f "$dir/rtl/part.f" >"$dir/2.txt" 2>&1 & b=$!
$run "RTL, 100 files" 800 -f "$dir/rtl/small.f" >"$dir/3.txt" 2>&1 & c=$!
$run "12 MB netlist" 40 "$dir/netlist/netlist.v" >"$dir/4.txt" 2>&1 & d=$!
code=0
for p in $a $b $c $d; do wait "$p" || code=1; done
cat "$dir"/[1-4].txt
exit $code

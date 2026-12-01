#!/usr/bin/env bash
# Speed + RSS numbers for RESULTS.md. Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release 2>&1 | tail -1
B=../../tools/bench/results
for f in small big; do
  ./target/release/cst bench $B/$f.yaml 10
  node bench-node.mjs $B/$f.yaml 10
done
echo "--- peak RSS, big.yaml (Rust port, one lexer+parser run incl. line counter)"
/usr/bin/time -v ./target/release/cst run $B/big.yaml 2>&1 | grep -E "Maximum resident|Elapsed"
echo "--- peak RSS, big.yaml (eemeli Parser in Node 1 run)"
/usr/bin/time -v node bench-node.mjs $B/big.yaml 1 once 2>&1 | grep -E "Maximum resident|Elapsed"
echo "--- peak RSS, empty Node process"
/usr/bin/time -v node -e "0" 2>&1 | grep -E "Maximum resident"

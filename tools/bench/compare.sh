#!/usr/bin/env bash
# Instruction-count regression check (CI job `bench`, also runnable locally; needs valgrind and
# gungraun-runner, see tools/bench/README.md):  tools/bench/compare.sh <base-commit>
# Builds and benchmarks <base-commit> in a worktree (saved as baseline "base"), then benchmarks the
# current tree and exits non-zero when Ir regressed by more than the limit below, in any benchmark.
set -euo pipefail
base=${1:?usage: compare.sh <base-commit>}
limit='ir=5%' # Ir is deterministic to about 0.2% between runs; 5% leaves room for that and still catches a stray extra pass
root=$(git rev-parse --show-toplevel)
cd "$root"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target}
wt=$(mktemp -d)/base
git worktree add --detach "$wt" "$base"
trap 'git worktree remove --force "$wt"' EXIT
if [ -d "$wt/crates/oxyaml_benchmark" ]; then
  (cd "$wt" && cargo bench -p oxyaml_benchmark -- --save-baseline=base)
  compare=(--baseline=base)
else
  echo "no crates/oxyaml_benchmark at $base: nothing to compare against, running without a baseline"
  compare=()
fi
# Both trees share one target dir (so the registry dependencies are built once, and gungraun finds
# the baseline). Cargo decides "fresh" by file mtimes and the worktree's files are newer than ours,
# so the head would reuse the base's binary: touch the head's sources to force a rebuild.
find crates -name '*.rs' -exec touch {} +
cargo bench -p oxyaml_benchmark -- "${compare[@]}" --callgrind-limits="$limit" --regression-fail-fast

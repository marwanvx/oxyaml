#!/usr/bin/env bash
# Builds the seed corpus for fuzz_parse at fuzz/corpus/fuzz_parse (generated, not committed).
# Each seed gets a leading option byte (0..7: version, custom tags, document text) so the fuzzer starts with every
# option set on every file. Run from anywhere; needs `cargo xtask corpus` first for the large corpus sets.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/fuzz/corpus/fuzz_parse"
mkdir -p "$out"
n=0
while IFS= read -r -d '' f; do
  # Skip big files: libFuzzer's default -max_len is 4096 and mutation works best on small seeds.
  [ "$(stat -c %s "$f")" -le 4000 ] || continue
  sel=$((n % 8))
  { printf "\\x0$sel"; cat "$f"; } > "$out/seed-$n"
  n=$((n + 1))
done < <(find "$root/tools/corpus/smoke" "$root/tools/corpus/broken" "$root/tools/corpus/unicode" \
  "$root/tools/syntax-diff/cases" -type f \( -name '*.yaml' -o -name '*.yml' \) -print0 2>/dev/null | sort -z)
echo "fuzz/seed.sh: $n seeds in $out"

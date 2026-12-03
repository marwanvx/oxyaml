#!/usr/bin/env bash
# Builds the seed corpora for fuzz_parse (fuzz/corpus/fuzz_parse) and fuzz_schema (fuzz/corpus/fuzz_schema);
# both are generated from checked-in fixtures. Generated seeds get a leading option byte so the fuzzer starts
# with varied options. Checked-in regression inputs already include that byte. Run from anywhere.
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

schema_out="$root/fuzz/corpus/fuzz_schema"
mkdir -p "$schema_out"
tmp="$schema_out/.seed.tmp"
trap 'rm -f "$tmp"' EXIT
m=0
while IFS= read -r -d '' f; do
  has_second="$(jq -r 'if (.text | type) == "string" and (.schemas | type) == "array" and (.schemas | length) >= 1 then (if (.schemas | length) >= 2 then "1" else "0" end) else "skip" end' "$f")"
  [ "$has_second" != "skip" ] || continue
  sel=$((m % 16))
  if [ "$has_second" = "1" ]; then
    sel=$((sel | 8))
  fi
  {
    printf "\\x$(printf '%02x' "$sel")"
    jq -j '.schemas[0].schema | tojson' "$f"
    printf '\x00'
    jq -j '.text' "$f"
    if [ "$has_second" = "1" ]; then
      printf '\x00'
      jq -j '.schemas[1].schema | tojson' "$f"
    fi
  } > "$tmp"
  if [ "$(stat -c %s "$tmp")" -le 8000 ]; then
    mv "$tmp" "$schema_out/seed-$m"
    m=$((m + 1))
  else
    rm -f "$tmp"
  fi
done < <(find "$root/tools/corpus/yls-schema-tests" -maxdepth 1 -type f -name '*.json' -print0 2>/dev/null | sort -z)
echo "fuzz/seed.sh: $m seeds in $schema_out"

shopt -s nullglob
for corpus in "$out" "$schema_out"; do
  regressions=("$root/fuzz/regressions/${corpus##*/}/"*)
  for input in "${regressions[@]}"; do
    cp "$input" "$corpus/regression-${input##*/}"
  done
  echo "fuzz/seed.sh: ${#regressions[@]} regressions in $corpus"
done

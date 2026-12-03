#!/usr/bin/env bash
set -euo pipefail

cd "$SRC/oxyaml"
# Let rustup select the repository's pinned toolchain instead of the image's nightly.
unset RUSTUP_TOOLCHAIN
rust_target=x86_64-unknown-linux-gnu
target_dir="$WORK/cargo-target"
RUSTC_BOOTSTRAP=1 cargo fuzz build -O --sanitizer address --target "$rust_target" --target-dir "$target_dir"

fuzz/seed.sh
for target in fuzz_parse fuzz_schema; do
  cp "$target_dir/$rust_target/release/$target" "$OUT/$target"
  cp fuzz/yaml.dict "$OUT/$target.dict"
  zip -jq "$OUT/${target}_seed_corpus.zip" "fuzz/corpus/$target/"*
done

printf '[libfuzzer]\nmax_len = 4096\n' > "$OUT/fuzz_parse.options"
printf '[libfuzzer]\nmax_len = 8192\n' > "$OUT/fuzz_schema.options"

//! `cargo bench -p oxyaml_benchmark`: instruction counts (Ir) of `oxyaml_syntax::parse`.
//!
//! The input is built by `setup`, outside the measured function. Syntax-diagnostics benchmarks
//! (M1 task 2.x) get their own `#[library_benchmark]` function and group next to `parse`.

use std::hint::black_box;

use gungraun::{library_benchmark, library_benchmark_group, main};
use oxyaml_benchmark::{BIG, SMALL, bench_input};
use oxyaml_syntax::ParseOptions;

#[library_benchmark]
#[bench::small(args = (SMALL), setup = bench_input)]
#[bench::big(args = (BIG), setup = bench_input)]
fn parse(input: String) -> oxyaml_syntax::ParsedFile {
    black_box(oxyaml_syntax::parse(
        black_box(&input),
        &ParseOptions::default(),
    ))
}

library_benchmark_group!(name = parse_group; benchmarks = parse);

main!(library_benchmark_groups = parse_group);

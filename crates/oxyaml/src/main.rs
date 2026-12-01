//! `oxyaml` binary. `oxyaml` (or `oxyaml --stdio`, `oxyaml server`) runs the language server;
//! `oxyaml check` validates files from the command line (milestone M4).

fn main() {
    if let Some("--version" | "-V") = std::env::args().nth(1).as_deref() {
        println!("oxyaml {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    eprintln!(
        "oxyaml {}: language server not built yet (see docs/PLAN.md)",
        env!("CARGO_PKG_VERSION")
    );
    std::process::exit(2);
}

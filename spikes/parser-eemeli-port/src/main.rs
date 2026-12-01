use parser_eemeli_port::{dump, lexer::Lexer, parser};
use std::time::Instant;

fn read(path: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // cst dump FILE...   -> one JSON array per line (the CST token list)
        Some("dump") => {
            for p in &args[1..] {
                let Some(src) = read(p) else {
                    println!("null");
                    continue;
                };
                let r = parser::parse(&src, false);
                let mut out = String::new();
                dump::tokens(&mut out, &r.tokens);
                println!("{out}");
            }
        }
        // cst bench FILE N   -> median / min ms of N runs, lexer only and lexer+parser
        Some("bench") => {
            let (Some(p), Some(n)) = (args.get(1), args.get(2).and_then(|v| v.parse::<usize>().ok())) else {
                eprintln!("usage: cst bench FILE N");
                return;
            };
            let Some(src) = read(p) else { return };
            let med = |mut v: Vec<f64>| {
                v.sort_by(|a, b| a.total_cmp(b));
                v[v.len() / 2]
            };
            let mut lex = Vec::new();
            let mut full = Vec::new();
            let mut dropt = Vec::new();
            for _ in 0..n {
                let t = Instant::now();
                let mut c = 0usize;
                Lexer::new(&src, |s| c += s.len()).lex();
                std::hint::black_box(c);
                lex.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                let r = parser::parse(&src, true);
                std::hint::black_box(r.tokens.len());
                full.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                drop(r);
                dropt.push(t.elapsed().as_secs_f64() * 1e3);
            }
            println!("{{\"file\":\"{p}\",\"bytes\":{},\"runs\":{n},\"lexer_ms_median\":{:.3},\"lexer_parser_ms_median\":{:.3},\"tree_drop_ms_median\":{:.3}}}", src.len(), med(lex), med(full), med(dropt));
        }
        // cst run FILE   -> a single lexer+parser run (for /usr/bin/time -v peak RSS)
        Some("run") => {
            let Some(src) = args.get(1).and_then(|p| read(p)) else { return };
            let r = parser::parse(&src, true);
            println!("{} top-level tokens", r.tokens.len());
            if args.get(2).map(String::as_str) == Some("leak") {
                std::mem::forget(r); // skip the (recursive) drop of the tree
            }
        }
        Some("sizes") => {
            use parser_eemeli_port::cst::*;
            println!("Tok={} Node={} Item={} Scalar={}", std::mem::size_of::<Tok>(), std::mem::size_of::<Node>(), std::mem::size_of::<Item>(), std::mem::size_of::<Scalar>());
        }
        _ => eprintln!("usage: cst dump FILE... | bench FILE N | run FILE"),
    }
}

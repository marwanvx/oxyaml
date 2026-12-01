use std::time::Instant;

// Returns Some((line, col, message)) for the first error (1-based line/col, col in chars), None if clean.
// Biome additionally returns all errors via parse_all.
fn lc(text: &str, byte: usize) -> (usize, usize) {
    let b = byte.min(text.len());
    let mut b = b;
    while !text.is_char_boundary(b) { b -= 1; }
    let pre = &text[..b];
    let line = pre.matches('\n').count() + 1;
    let start = pre.rfind('\n').map(|i| i + 1).unwrap_or(0);
    (line, pre[start..].chars().count() + 1)
}

#[cfg(feature = "yaml_parser")]
fn parse(text: &str) -> Option<(usize, usize, String)> {
    match yaml_parser::parse(text) {
        Ok(_) => None,
        Err(e) => {
            // offset is relative to the BOM-stripped input
            let off = e.offset() + (text.len() - text.trim_start_matches('\u{feff}').len());
            let (l, c) = lc(text, off);
            Some((l, c, e.message().to_string()))
        }
    }
}

#[cfg(feature = "saphyr")]
fn parse(text: &str) -> Option<(usize, usize, String)> {
    let p = saphyr_parser::Parser::new_from_str(text);
    for ev in p {
        if let Err(e) = ev {
            let m = e.marker();
            return Some((m.line(), m.col() + 1, e.info().to_string()));
        }
    }
    None
}

#[cfg(feature = "rlsp")]
fn parse(text: &str) -> Option<(usize, usize, String)> {
    for ev in rlsp_yaml_parser::parse_events(text) {
        if let Err(e) = ev {
            return Some((e.pos.line, e.pos.column + 1, e.message.clone()));
        }
    }
    None
}

#[cfg(feature = "biome")]
fn parse(text: &str) -> Option<(usize, usize, String)> {
    let p = biome_yaml_parser::parse_yaml(text);
    for d in p.diagnostics() {
        if d.is_error() {
            let off = d.span().map(|s| u32::from(s.start()) as usize).unwrap_or(0);
            let (l, c) = lc(text, off);
            return Some((l, c, format!("{:?}", d.message)));
        }
    }
    None
}

#[cfg(feature = "yaml_parser")]
fn lossless(text: &str) -> Option<bool> {
    let t = yaml_parser::parse(text).ok()?;
    Some(t.text().to_string() == text.trim_start_matches('\u{feff}'))
}
#[cfg(feature = "biome")]
fn lossless(text: &str) -> Option<bool> {
    use biome_rowan::AstNode;
    let p = biome_yaml_parser::parse_yaml(text);
    Some(p.syntax().text_with_trivia().to_string() == text)
}
#[cfg(not(any(feature = "yaml_parser", feature = "biome")))]
fn lossless(_: &str) -> Option<bool> { None }

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("--bench") {
        let text = String::from_utf8_lossy(&std::fs::read(&args[1]).unwrap()).into_owned();
        let n: usize = args[2].parse().unwrap();
        let mut ts = vec![];
        for _ in 0..n {
            let t = Instant::now();
            std::hint::black_box(parse(std::hint::black_box(&text)));
            ts.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{:.3}", ts[ts.len() / 2]);
        return;
    }
    let ll = args.first().map(|s| s.as_str()) == Some("--lossless");
    let files = if ll { &args[1..] } else { &args[..] };
    for f in files {
        let bytes = match std::fs::read(f) { Ok(b) => b, Err(_) => continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if ll {
            println!("{{\"file\":\"{}\",\"lossless\":{}}}", esc(f), match lossless(&text) { Some(b) => b.to_string(), None => "null".into() });
            continue;
        }
        let r = std::panic::catch_unwind(|| parse(&text));
        match r {
            Ok(None) => println!("{{\"file\":\"{}\",\"errors\":[]}}", esc(f)),
            Ok(Some((l, c, m))) => println!("{{\"file\":\"{}\",\"errors\":[{{\"line\":{},\"col\":{},\"message\":\"{}\"}}]}}", esc(f), l, c, esc(&m)),
            Err(_) => println!("{{\"file\":\"{}\",\"errors\":[],\"panic\":true}}", esc(f)),
        }
    }
}

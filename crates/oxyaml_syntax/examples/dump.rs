//! Dumps for tools/syntax-diff: `cargo run --release -p oxyaml_syntax --example dump -- cst|doc|ast FILE...`
//! prints one JSON line per file (`cst`: the CST token list in eemeli/yaml's shape; `doc`: the composed
//! documents in the shape of tools/syntax-diff/modes/doc.mjs; offsets in UTF-8 bytes, `null` for an unreadable
//! file). `run FILE` does a single parse (for timing and peak memory).
use oxyaml_syntax::cst::{self, Item, Key, Node, Prop, Tok};
use oxyaml_syntax::{
    Ast, AstId, AstKind, CustomTag, NodeKind, ParseOptions, ScalarValue, Source, Version,
    YamlDocument, YamlError,
};
use std::collections::HashMap;
use std::fmt::Write;

fn s(out: &mut String, v: &str) {
    out.push('"');
    for c in v.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn tok(out: &mut String, t: &Tok<'_>) {
    out.push_str("{\"type\":");
    s(out, t.ty.as_str());
    let _ = write!(
        out,
        ",\"offset\":{},\"indent\":{},\"source\":",
        t.offset, t.indent
    );
    s(out, t.source);
    out.push('}');
}

fn toks(out: &mut String, ts: &[Tok<'_>]) {
    out.push('[');
    for (i, t) in ts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        tok(out, t);
    }
    out.push(']');
}

fn item(out: &mut String, it: &Item<'_>) {
    out.push_str("{\"start\":");
    toks(out, &it.start);
    match &it.key {
        Key::Absent => {}
        Key::Null => out.push_str(",\"key\":null"),
        Key::Node(n) => {
            out.push_str(",\"key\":");
            node(out, n);
        }
    }
    if let Some(sep) = &it.sep {
        out.push_str(",\"sep\":");
        toks(out, sep);
    }
    if let Some(v) = &it.value {
        out.push_str(",\"value\":");
        node(out, v);
    }
    if it.explicit_key {
        out.push_str(",\"explicitKey\":true");
    }
    out.push('}');
}

fn items(out: &mut String, its: &[Item<'_>]) {
    out.push('[');
    for (i, t) in its.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        item(out, t);
    }
    out.push(']');
}

#[allow(clippy::too_many_lines)] // one flat match over the node kinds
fn node(out: &mut String, n: &Node<'_>) {
    match n {
        Node::Source(t) => tok(out, t),
        Node::Directive { offset, source } => {
            let _ = write!(
                out,
                "{{\"type\":\"directive\",\"offset\":{offset},\"source\":"
            );
            s(out, source);
            out.push('}');
        }
        Node::Error {
            offset,
            message,
            source,
        } => {
            let _ = write!(out, "{{\"type\":\"error\",\"offset\":{offset},\"message\":");
            s(out, message);
            out.push_str(",\"source\":");
            s(out, source);
            out.push('}');
        }
        Node::Document(d) => {
            let _ = write!(
                out,
                "{{\"type\":\"document\",\"offset\":{},\"start\":",
                d.offset
            );
            toks(out, &d.start);
            if let Some(v) = &d.value {
                out.push_str(",\"value\":");
                node(out, v);
            }
            if let Some(e) = &d.end {
                out.push_str(",\"end\":");
                toks(out, e);
            }
            out.push('}');
        }
        Node::DocEnd(d) => {
            let _ = write!(
                out,
                "{{\"type\":\"doc-end\",\"offset\":{},\"source\":",
                d.offset
            );
            s(out, d.source);
            if let Some(e) = &d.end {
                out.push_str(",\"end\":");
                toks(out, e);
            }
            out.push('}');
        }
        Node::Scalar(sc) => {
            out.push_str("{\"type\":");
            s(out, sc.ty.as_str());
            let _ = write!(
                out,
                ",\"offset\":{},\"indent\":{},\"source\":",
                sc.offset, sc.indent
            );
            s(out, sc.source);
            if let Some(e) = &sc.end {
                out.push_str(",\"end\":");
                toks(out, e);
            }
            out.push('}');
        }
        Node::BlockScalar(b) => {
            let _ = write!(
                out,
                "{{\"type\":\"block-scalar\",\"offset\":{},\"indent\":{},\"props\":[",
                b.offset, b.indent
            );
            for (i, p) in b.props.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                match p {
                    Prop::Tok(t) => tok(out, t),
                    Prop::Node(n) => node(out, n),
                }
            }
            out.push_str("],\"source\":");
            s(out, b.source);
            out.push('}');
        }
        Node::BlockMap(c) | Node::BlockSeq(c) => {
            let ty = if matches!(n, Node::BlockMap(_)) {
                "block-map"
            } else {
                "block-seq"
            };
            let _ = write!(
                out,
                "{{\"type\":\"{ty}\",\"offset\":{},\"indent\":{},\"items\":",
                c.offset, c.indent
            );
            items(out, &c.items);
            out.push('}');
        }
        Node::Flow(f) => {
            let _ = write!(
                out,
                "{{\"type\":\"flow-collection\",\"offset\":{},\"indent\":{},\"start\":",
                f.offset, f.indent
            );
            tok(out, &f.start);
            out.push_str(",\"items\":");
            items(out, &f.items);
            out.push_str(",\"end\":");
            toks(out, &f.end);
            out.push('}');
        }
    }
}

fn tokens(out: &mut String, ts: &[Node<'_>]) {
    out.push('[');
    for (i, t) in ts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        node(out, t);
    }
    out.push(']');
}

// ---- doc mode: the composed documents

fn units(out: &mut String, u: &[u16]) {
    out.push('"');
    for r in char::decode_utf16(u.iter().copied()) {
        match r {
            Ok(c) => {
                let mut b = [0u8; 4];
                let t = c.encode_utf8(&mut b);
                let mut tmp = String::new();
                s(&mut tmp, t);
                out.push_str(&tmp[1..tmp.len() - 1]);
            }
            Err(e) => {
                let _ = write!(out, "\\u{:04x}", e.unpaired_surrogate());
            }
        }
    }
    out.push('"');
}

fn value(out: &mut String, v: &ScalarValue) {
    match v {
        ScalarValue::Null => out.push_str("{\"t\":\"null\"}"),
        ScalarValue::Undefined => out.push_str("{\"t\":\"undef\"}"),
        ScalarValue::Bool(b) => {
            let _ = write!(out, "{{\"t\":\"bool\",\"v\":{b}}}");
        }
        ScalarValue::Number(n) => {
            if n.is_nan() {
                out.push_str("{\"t\":\"num\",\"v\":\"NaN\"}");
            } else {
                let _ = write!(out, "{{\"t\":\"num\",\"v\":\"{:016x}\"}}", n.to_bits());
            }
        }
        ScalarValue::String(t) => {
            out.push_str("{\"t\":\"str\",\"v\":");
            s(out, t);
            out.push('}');
        }
        ScalarValue::Binary(b) => {
            out.push_str("{\"t\":\"bin\",\"v\":\"");
            for x in b {
                let _ = write!(out, "{x:02x}");
            }
            out.push_str("\"}");
        }
        ScalarValue::Timestamp(ms) => {
            if ms.is_nan() {
                out.push_str("{\"t\":\"date\",\"v\":\"NaN\"}");
            } else {
                let _ = write!(out, "{{\"t\":\"date\",\"v\":\"{:016x}\"}}", ms.to_bits());
            }
        }
        ScalarValue::MergeKey => out.push_str("{\"t\":\"sym\"}"),
        ScalarValue::LoneSurrogateString(u) => {
            out.push_str("{\"t\":\"str\",\"v\":");
            units(out, u);
            out.push('}');
        }
    }
}

fn range3(out: &mut String, r: oxyaml_syntax::NodeRange) {
    let _ = write!(
        out,
        "[{},{},{}]",
        u32::from(r.start),
        u32::from(r.value_end),
        u32::from(r.end)
    );
}

fn dnode(out: &mut String, n: &oxyaml_syntax::Node, src: &str) {
    out.push_str("{\"range\":");
    range3(out, n.range);
    let _ = write!(out, ",\"spaceBefore\":{}", n.space_before);
    if let Some(t) = &n.tag {
        out.push_str(",\"tag\":");
        s(out, t);
    }
    if let Some(a) = &n.anchor {
        // the anchor token must be "&" + name in the source: the oracle cannot say where the token is
        let r = std::ops::Range::<usize>::from(a.range);
        assert_eq!(
            src.get(r),
            Some(format!("&{}", a.name).as_str()),
            "anchor range"
        );
        out.push_str(",\"anchor\":");
        s(out, &a.name);
    }
    if let Some(c) = &n.comment {
        out.push_str(",\"comment\":");
        s(out, c);
    }
    if let Some(c) = &n.comment_before {
        out.push_str(",\"commentBefore\":");
        s(out, c);
    }
    if let Some(r) = n.custom_tag_return_type {
        let _ = write!(out, ",\"customTagReturnType\":\"{}\"", r.as_str());
    }
    match &n.kind {
        NodeKind::Scalar(sc) => {
            out.push_str(",\"kind\":\"scalar\"");
            if let Some(st) = sc.style {
                let _ = write!(out, ",\"type\":\"{}\"", st.as_str());
            }
            out.push_str(",\"value\":");
            value(out, &sc.value);
        }
        NodeKind::Map(m) => {
            let _ = write!(out, ",\"kind\":\"map\",\"flow\":{},\"items\":[", m.flow);
            for (i, p) in m.items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"key\":");
                dnode(out, &p.key, src);
                out.push_str(",\"value\":");
                match &p.value {
                    Some(v) => dnode(out, v, src),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            out.push(']');
        }
        NodeKind::Seq(q) => {
            let _ = write!(out, ",\"kind\":\"seq\",\"flow\":{},\"items\":[", q.flow);
            for (i, it) in q.items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                dnode(out, it, src);
            }
            out.push(']');
        }
        NodeKind::PairSeq(q) => {
            let _ = write!(out, ",\"kind\":\"seq\",\"flow\":{},\"items\":[", q.flow);
            for (i, p) in q.items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str("{\"kind\":\"pair\",\"key\":");
                dnode(out, &p.key, src);
                out.push_str(",\"value\":");
                match &p.value {
                    Some(v) => dnode(out, v, src),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            out.push(']');
        }
        NodeKind::Alias(a) => {
            out.push_str(",\"kind\":\"alias\",\"source\":");
            s(out, &a.source);
        }
    }
    out.push('}');
}

fn derrors(out: &mut String, es: &[YamlError]) {
    out.push('[');
    for (i, e) in es.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{{\"code\":\"{}\",\"message\":", e.code.as_str());
        s(out, &e.message);
        let _ = write!(
            out,
            ",\"pos\":[{},{}]}}",
            u32::from(e.range.start()),
            u32::from(e.range.end())
        );
    }
    out.push(']');
}

fn ddoc(out: &mut String, d: &YamlDocument, src: &str) {
    out.push_str("{\"errors\":");
    derrors(out, &d.errors);
    out.push_str(",\"warnings\":");
    derrors(out, &d.warnings);
    let _ = write!(
        out,
        ",\"version\":\"{}\",\"explicit\":{},\"docStart\":{},\"docEnd\":{},\"tags\":{{",
        d.directives.yaml.version.as_str(),
        d.directives.yaml.explicit,
        d.directives.doc_start,
        d.directives.doc_end
    );
    for (i, (h, p)) in d.directives.tags.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        s(out, h);
        out.push(':');
        s(out, p);
    }
    out.push_str("},\"range\":");
    range3(out, d.range);
    if let Some(c) = &d.comment {
        out.push_str(",\"comment\":");
        s(out, c);
    }
    if let Some(c) = &d.comment_before {
        out.push_str(",\"commentBefore\":");
        s(out, c);
    }
    out.push_str(",\"contents\":");
    match &d.contents {
        Some(n) => dnode(out, n, src),
        None => out.push_str("null"),
    }
    out.push('}');
}

// ---- ast mode: the converted trees (tools/syntax-diff/modes/ast.mjs)

fn anode(
    out: &mut String,
    ast: &Ast,
    id: AstId,
    sources: &[Source<'_>],
    ids: &mut HashMap<AstId, usize>,
) {
    let next = ids.len();
    let me = *ids.entry(id).or_insert(next);
    let n = ast.node(id);
    let _ = write!(out, "{{\"id\":{me},\"parent\":");
    match n.parent {
        None => out.push_str("null"),
        Some(p) => {
            let _ = match ids.get(&p) {
                Some(i) => write!(out, "{i}"),
                None => write!(out, "-1"),
            };
        }
    }
    let _ = write!(
        out,
        ",\"type\":\"{}\",\"offset\":{},\"length\":{}",
        n.type_name(),
        u32::from(n.offset),
        u32::from(n.length)
    );
    match sources.get(n.source.index()) {
        Some(Source::Node(c)) => {
            let kind = match c.kind {
                NodeKind::Scalar(_) => "scalar",
                NodeKind::Map(_) => "map",
                NodeKind::Seq(_) | NodeKind::PairSeq(_) => "seq",
                NodeKind::Alias(_) => "alias",
            };
            let _ = write!(out, ",\"src\":[\"{kind}\",{}]", u32::from(c.range.start));
        }
        Some(Source::Pair(p)) => {
            let _ = write!(out, ",\"src\":[\"pair\",{}]", u32::from(p.key.range.start));
        }
        None => out.push_str(",\"src\":null"),
    }
    if let Some(r) = n.custom_tag_return_type {
        let _ = write!(out, ",\"customTagReturnType\":\"{}\"", r.as_str());
    }
    match &n.kind {
        AstKind::Object { properties: kids } | AstKind::Array { items: kids } => {
            let name = if matches!(n.kind, AstKind::Object { .. }) {
                "properties"
            } else {
                "items"
            };
            let _ = write!(out, ",\"{name}\":[");
            for (i, k) in kids.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                anode(out, ast, *k, sources, ids);
            }
            out.push(']');
        }
        AstKind::Property { key, value: v } => {
            out.push_str(",\"key\":");
            match key {
                Some(k) => anode(out, ast, *k, sources, ids),
                None => out.push_str("null"),
            }
            out.push_str(",\"value\":");
            match v {
                Some(k) => anode(out, ast, *k, sources, ids),
                None => out.push_str("null"),
            }
        }
        AstKind::String(t) => {
            out.push_str(",\"value\":");
            value(out, &ScalarValue::from(t.clone()));
        }
        AstKind::Number {
            value: v,
            is_integer,
        } => {
            out.push_str(",\"value\":");
            value(out, &ScalarValue::Number(*v));
            let _ = write!(out, ",\"isInteger\":{is_integer}");
        }
        AstKind::Boolean { value: v, source } => {
            let _ = write!(out, ",\"value\":{v},\"source\":");
            value(out, &ScalarValue::from((**source).clone()));
        }
        AstKind::Null => {}
    }
    out.push('}');
}

fn adoc(out: &mut String, d: &YamlDocument) {
    out.push_str("{\"root\":");
    match d.ast.root() {
        Some(root) => anode(out, &d.ast, root, &d.sources(), &mut HashMap::new()),
        None => out.push_str("null"),
    }
    out.push('}');
}

fn read(path: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("cst") => {
            for p in args.iter().skip(1) {
                let Some(src) = read(p) else {
                    println!("null");
                    continue;
                };
                let bump = bumpalo::Bump::new();
                let r = cst::parse(&src, false, &bump);
                let mut out = String::new();
                tokens(&mut out, &r.tokens);
                println!("{out}");
            }
        }
        Some(mode @ ("doc" | "ast")) => {
            // doc|ast [--version 1.1|1.2] [--custom-tag STR]... FILE...
            let mut options = ParseOptions::default();
            let mut custom: Vec<&str> = Vec::new();
            let mut rest = args.iter().skip(1).peekable();
            while let Some(flag) = rest.next_if(|a| a.starts_with("--")) {
                let value = rest.next().expect("flag value");
                match flag.as_str() {
                    "--version" if value == "1.1" => options.version = Version::V1_1,
                    "--version" => {}
                    _ => custom.push(value),
                }
            }
            options.custom_tags = CustomTag::from_settings(&custom);
            for p in rest {
                let Some(src) = read(p) else {
                    println!("null");
                    continue;
                };
                // ast mode builds the trees as yls's cache does: the open document is the text itself
                let file = oxyaml_syntax::parse_with(&src, &options, Some(&src));
                let mut out = String::from("[");
                for (i, d) in file.documents.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if mode == "doc" {
                        ddoc(&mut out, d, &src);
                    } else {
                        adoc(&mut out, d);
                    }
                }
                out.push(']');
                println!("{out}");
            }
        }
        Some("astrun") => {
            // astrun FILE: parse and convert once; node counts and time of the conversion
            let Some(src) = args.get(1).and_then(|p| read(p)) else {
                return;
            };
            let t = std::time::Instant::now();
            let file = oxyaml_syntax::parse_with(&src, &ParseOptions::default(), Some(&src));
            let nodes: usize = file.documents.iter().map(|d| d.ast.len()).sum();
            println!("{nodes} arena nodes, {:?}", t.elapsed());
        }
        Some("run") => {
            let Some(src) = args.get(1).and_then(|p| read(p)) else {
                return;
            };
            // median of 5 runs per stage: CST only, then the whole `parse_with` (CST, compose, AST)
            let median = |f: &dyn Fn()| {
                let mut t: Vec<_> = (0..5)
                    .map(|_| {
                        let s = std::time::Instant::now();
                        f();
                        s.elapsed()
                    })
                    .collect();
                t.sort();
                t[2]
            };
            let cst_t = median(&|| {
                let bump = bumpalo::Bump::new();
                drop(std::hint::black_box(cst::parse(&src, true, &bump)));
            });
            let all_t = median(&|| {
                drop(std::hint::black_box(oxyaml_syntax::parse_with(
                    &src,
                    &ParseOptions::default(),
                    None,
                )));
            });
            println!("cst {cst_t:?}, parse_with {all_t:?}");
        }
        _ => eprintln!("usage: dump cst|doc|ast FILE... | run FILE"),
    }
}

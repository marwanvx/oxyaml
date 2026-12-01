//! JSON dump of the CST, same shape as cst-dump.mjs (eemeli's tokens, offsets in UTF-8 bytes).
use crate::cst::*;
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
    let _ = write!(out, ",\"offset\":{},\"indent\":{},\"source\":", t.offset, t.indent);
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

pub fn node(out: &mut String, n: &Node<'_>) {
    match n {
        Node::Source(t) => tok(out, t),
        Node::Directive { offset, source } => {
            let _ = write!(out, "{{\"type\":\"directive\",\"offset\":{offset},\"source\":");
            s(out, source);
            out.push('}');
        }
        Node::Error { offset, message, source } => {
            let _ = write!(out, "{{\"type\":\"error\",\"offset\":{offset},\"message\":");
            s(out, message);
            out.push_str(",\"source\":");
            s(out, source);
            out.push('}');
        }
        Node::Document(d) => {
            let _ = write!(out, "{{\"type\":\"document\",\"offset\":{},\"start\":", d.offset);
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
            let _ = write!(out, "{{\"type\":\"doc-end\",\"offset\":{},\"source\":", d.offset);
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
            let _ = write!(out, ",\"offset\":{},\"indent\":{},\"source\":", sc.offset, sc.indent);
            s(out, sc.source);
            if let Some(e) = &sc.end {
                out.push_str(",\"end\":");
                toks(out, e);
            }
            out.push('}');
        }
        Node::BlockScalar(b) => {
            let _ = write!(out, "{{\"type\":\"block-scalar\",\"offset\":{},\"indent\":{},\"props\":[", b.offset, b.indent);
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
            let ty = if matches!(n, Node::BlockMap(_)) { "block-map" } else { "block-seq" };
            let _ = write!(out, "{{\"type\":\"{ty}\",\"offset\":{},\"indent\":{},\"items\":", c.offset, c.indent);
            items(out, &c.items);
            out.push('}');
        }
        Node::Flow(f) => {
            let _ = write!(out, "{{\"type\":\"flow-collection\",\"offset\":{},\"indent\":{},\"start\":", f.offset, f.indent);
            tok(out, &f.start);
            out.push_str(",\"items\":");
            items(out, &f.items);
            out.push_str(",\"end\":");
            toks(out, &f.end);
            out.push('}');
        }
    }
}

pub fn tokens(out: &mut String, ts: &[Node<'_>]) {
    out.push('[');
    for (i, t) in ts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        node(out, t);
    }
    out.push(']');
}

use std::fmt::Write as _;

use oxyaml_syntax::{JsString, MAX_DEPTH, json_stringify};

use super::{Ast, Chomping, Node, NodeId, NodeKind, Point};

enum Event<'a> {
    Node(NodeId, usize),
    List(&'a [NodeId], usize),
    Text(&'static str),
}

impl Ast {
    /// Serialize the yaml-unist-parser shape, including the root's extracted comments. Byte offsets
    /// and parent links are internal fields. Escapes preserve JS strings containing lone surrogates.
    pub fn to_json(&self) -> String {
        let mut output = String::new();
        let mut pending = vec![Event::Node(self.root, 0)];
        while let Some(event) = pending.pop() {
            match event {
                Event::Text(text) => output.push_str(text),
                Event::Node(id, depth) => {
                    // A collection contributes at most itself, the item, and the key/value wrapper.
                    if let Some(node) = self.get(id).filter(|_| depth <= MAX_DEPTH * 3 + 8) {
                        write_node(node, depth, &mut output, &mut pending);
                    } else {
                        output.push_str("null");
                    }
                }
                Event::List(ids, depth) => {
                    output.push('[');
                    pending.push(Event::Text("]"));
                    for (i, &id) in ids.iter().enumerate().rev() {
                        pending.push(Event::Node(id, depth));
                        if i > 0 {
                            pending.push(Event::Text(","));
                        }
                    }
                }
            }
        }
        output
    }
}

fn write_node<'a>(node: &'a Node, depth: usize, output: &mut String, pending: &mut Vec<Event<'a>>) {
    let _ = write!(
        output,
        "{{\"type\":\"{}\",\"position\":{{\"start\":",
        node.kind.as_str()
    );
    write_point(output, node.position.start);
    output.push_str(",\"end\":");
    write_point(output, node.position.end);
    output.push('}');
    write_fields(&node.kind, output);
    let depth = depth + 1;
    pending.push(Event::Text("}"));
    if let NodeKind::Root { comments } = &node.kind {
        push_list(pending, ",\"comments\":", comments, depth);
    }
    if node.kind.is_parent() {
        push_list(pending, ",\"children\":", &node.children, depth);
    }
    if node.kind.has_end_comments() {
        push_list(pending, ",\"endComments\":", &node.end_comments, depth);
    }
    if node.kind.has_trailing_comment() {
        push_node(
            pending,
            ",\"trailingComment\":",
            node.trailing_comment,
            depth,
        );
    }
    if matches!(
        node.kind,
        NodeKind::BlockFolded(_) | NodeKind::BlockLiteral(_)
    ) {
        push_node(
            pending,
            ",\"indicatorComment\":",
            node.indicator_comment,
            depth,
        );
    }
    if node.kind.has_leading_comments() {
        push_list(
            pending,
            ",\"leadingComments\":",
            &node.leading_comments,
            depth,
        );
    }
    if let Some(content) = &node.content {
        push_list(
            pending,
            ",\"middleComments\":",
            &content.middle_comments,
            depth,
        );
        push_node(pending, ",\"tag\":", content.tag, depth);
        push_node(pending, ",\"anchor\":", content.anchor, depth);
    }
}

fn write_fields(kind: &NodeKind, output: &mut String) {
    match kind {
        NodeKind::Tag(value)
        | NodeKind::Anchor(Some(value))
        | NodeKind::Alias(value)
        | NodeKind::Comment(value) => {
            output.push_str(",\"value\":");
            output.push_str(&json_stringify(value));
        }
        NodeKind::Plain(value) | NodeKind::QuoteSingle(value) | NodeKind::QuoteDouble(value) => {
            output.push_str(",\"value\":");
            write_js_string(output, value);
        }
        NodeKind::BlockLiteral(block) | NodeKind::BlockFolded(block) => {
            let chomping = match block.chomping {
                Chomping::Clip => "clip",
                Chomping::Keep => "keep",
                Chomping::Strip => "strip",
            };
            let _ = write!(output, ",\"chomping\":\"{chomping}\",\"indent\":");
            if let Some(indent) = block.indent {
                let _ = write!(output, "{indent}");
            } else {
                output.push_str("null");
            }
            output.push_str(",\"value\":");
            write_js_string(output, &block.value);
        }
        NodeKind::Document {
            directives_end_marker,
            document_end_marker,
        } => {
            let _ = write!(
                output,
                ",\"directivesEndMarker\":{directives_end_marker},\"documentEndMarker\":{document_end_marker}"
            );
        }
        NodeKind::Directive { name, parameters } => {
            let _ = write!(
                output,
                ",\"name\":{},\"parameters\":{}",
                json_stringify(name),
                serde_json::json!(parameters)
            );
        }
        _ => {}
    }
}

fn push_list<'a>(
    pending: &mut Vec<Event<'a>>,
    name: &'static str,
    children: &'a [NodeId],
    depth: usize,
) {
    pending.push(Event::List(children, depth));
    pending.push(Event::Text(name));
}

fn push_node(pending: &mut Vec<Event<'_>>, name: &'static str, id: Option<NodeId>, depth: usize) {
    pending.push(id.map_or(Event::Text("null"), |id| Event::Node(id, depth)));
    pending.push(Event::Text(name));
}

fn write_point(output: &mut String, point: Point) {
    let _ = write!(
        output,
        "{{\"line\":{},\"column\":{},\"offset\":{}}}",
        point.line, point.column, point.offset
    );
}

fn write_js_string(output: &mut String, value: &JsString) {
    match value {
        JsString::Valid(value) => output.push_str(&json_stringify(value)),
        JsString::Lone(units) => {
            output.push('"');
            for unit in units {
                let _ = write!(output, "\\u{unit:04x}");
            }
            output.push('"');
        }
    }
}

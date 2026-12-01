//! `textDocument/documentSymbol`: port of `services/documentSymbols.js` (hierarchical and flat), both breadth first and
//! limited per document root.

use oxyaml_syntax::{
    Ast, AstId, AstKind, NodeKind, ParsedFile, Source, YamlDocument, js_trim, number_to_string,
};

use crate::diagnostics::{Document, Range};
use crate::doc_text::Text;

/// The LSP `SymbolKind`s yls uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SymbolKind {
    Module = 2,
    Variable = 13,
    String = 15,
    Number = 16,
    Boolean = 17,
    Array = 18,
}

/// A JavaScript value as far as `containerName` can be one: yls concatenates `property.keyNode.value`, whatever its type is.
#[derive(Clone, PartialEq, Debug)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

impl JsValue {
    fn truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
        }
    }

    /// JS `String(value)`.
    fn to_js_string(&self) -> String {
        match self {
            Self::Undefined => "undefined".to_owned(),
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Number(n) => number_to_string(*n),
            Self::String(s) => s.clone(),
        }
    }
}

/// `SymbolInformation` (flat).
#[derive(Clone, PartialEq, Debug)]
pub struct FlatSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: Range,
    pub container_name: JsValue,
}

/// `DocumentSymbol` (hierarchical).
#[derive(Clone, PartialEq, Debug)]
pub struct HierarchicalSymbol {
    pub name: String,
    pub kind: SymbolKind,
    pub range: Range,
    pub selection_range: Range,
    pub children: Vec<HierarchicalSymbol>,
    pub detail: Option<String>,
}

/// What a symbol request computed. `limit_exceeded` is what yls reports through `onResultLimitExceeded`.
#[derive(Clone, PartialEq, Debug)]
pub struct Symbols<T> {
    pub symbols: Vec<T>,
    pub limit_exceeded: bool,
}

/// How many nodes to visit between two looks at the cancel flag.
const POLL: usize = 1024;

/// `findDocumentSymbols`: `None` when the file has no document, or when `cancelled` turned true.
pub fn flat_symbols(
    file: &ParsedFile,
    document: Document<'_>,
    limit: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Symbols<FlatSymbol>> {
    if file.documents.is_empty() {
        return None;
    }
    let text = Text::new(document);
    let mut out = Symbols {
        symbols: Vec::new(),
        limit_exceeded: false,
    };
    for yaml_document in &file.documents {
        let Some(root) = yaml_document.ast.root() else {
            continue;
        };
        let labels = Labels::new(yaml_document, text);
        let part = flat_root(&labels, root, limit, cancelled)?;
        out.limit_exceeded |= part.limit_exceeded;
        out.symbols.extend(part.symbols);
    }
    Some(out)
}

/// `findHierarchicalDocumentSymbols`.
pub fn hierarchical_symbols(
    file: &ParsedFile,
    document: Document<'_>,
    limit: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Symbols<HierarchicalSymbol>> {
    if file.documents.is_empty() {
        return None;
    }
    let text = Text::new(document);
    let mut out = Symbols {
        symbols: Vec::new(),
        limit_exceeded: false,
    };
    for yaml_document in &file.documents {
        let Some(root) = yaml_document.ast.root() else {
            continue;
        };
        let labels = Labels::new(yaml_document, text);
        let part = hierarchical_root(&labels, root, limit, cancelled)?;
        out.limit_exceeded |= part.limit_exceeded;
        out.symbols.extend(part.symbols);
    }
    Some(out)
}

/// The tree of one document with its composed nodes (the key labels read them).
struct Labels<'a> {
    ast: &'a Ast,
    sources: Vec<Source<'a>>,
    text: Text<'a>,
}

impl<'a> Labels<'a> {
    fn new(document: &'a YamlDocument, text: Text<'a>) -> Self {
        Self {
            ast: &document.ast,
            sources: document.sources(),
            text,
        }
    }

    fn kind(&self, id: AstId) -> SymbolKind {
        match self.ast.node(id).kind {
            AstKind::Object { .. } => SymbolKind::Module,
            AstKind::String(_) => SymbolKind::String,
            AstKind::Number { .. } => SymbolKind::Number,
            AstKind::Array { .. } => SymbolKind::Array,
            AstKind::Boolean { .. } => SymbolKind::Boolean,
            AstKind::Property { .. } | AstKind::Null => SymbolKind::Variable,
        }
    }

    fn range(&self, id: AstId) -> Range {
        let node = self.ast.node(id);
        self.text.range(
            u32::from(node.offset) as usize,
            u32::from(node.length) as usize,
        )
    }

    /// `property.keyNode.value`.
    fn key_value(&self, key: Option<AstId>) -> JsValue {
        match key.map(|k| &self.ast.node(k).kind) {
            Some(AstKind::String(s)) => JsValue::String(s.to_lossy().into_owned()),
            Some(AstKind::Number { value, .. }) => JsValue::Number(*value),
            Some(AstKind::Boolean { value, .. }) => JsValue::Bool(*value),
            Some(AstKind::Null) => JsValue::Null,
            _ => JsValue::Undefined,
        }
    }

    /// `getKeyLabel`.
    fn key_label(&self, key: Option<AstId>) -> String {
        let name = key.map_or_else(String::new, |key| self.key_source(key));
        let name = name.replace('\n', "↵");
        if js_trim(&name).is_empty() {
            format!("\"{name}\"")
        } else {
            name
        }
    }

    /// `keyNode.internalNode` as a name: `{}` for a mapping, `[]` for a sequence, else its `source`.
    fn key_source(&self, key: AstId) -> String {
        let node = self.ast.node(key);
        if let Some(Source::Node(composed)) = self.sources.get(node.source.index()) {
            match &composed.kind {
                NodeKind::Map(_) => return "{}".to_owned(),
                NodeKind::Seq(_) | NodeKind::PairSeq(_) => return "[]".to_owned(),
                NodeKind::Alias(alias) => return alias.source.clone(),
                NodeKind::Scalar(scalar) => {
                    if let Some(source) = &scalar.source {
                        return source.to_lossy().into_owned();
                    }
                }
            }
        }
        match &node.kind {
            AstKind::String(s) => s.to_lossy().into_owned(),
            AstKind::Boolean { source, .. } => source.to_lossy().into_owned(),
            AstKind::Object { .. } => "{}".to_owned(),
            AstKind::Array { .. } => "[]".to_owned(),
            // The scalar's source text of a number or null.
            AstKind::Number { .. } | AstKind::Null | AstKind::Property { .. } => {
                let (from, len) = (
                    u32::from(node.offset) as usize,
                    u32::from(node.length) as usize,
                );
                self.text
                    .text()
                    .get(from..from.saturating_add(len))
                    .unwrap_or("")
                    .to_owned()
            }
        }
    }

    /// `getDetail`.
    fn detail(&self, id: AstId) -> Option<String> {
        match &self.ast.node(id).kind {
            AstKind::Boolean { value, .. } => Some(value.to_string()),
            AstKind::Number { value, .. } => Some(number_to_string(*value)),
            AstKind::Null => Some("null".to_owned()),
            AstKind::String(s) => Some(s.to_lossy().into_owned()),
            AstKind::Array { items } => items.is_empty().then(|| "[]".to_owned()),
            AstKind::Object { properties } => properties.is_empty().then(|| "{}".to_owned()),
            AstKind::Property { .. } => None,
        }
    }
}

fn effective_limit(limit: u32) -> u32 {
    // `context.resultLimit || Number.MAX_VALUE`
    if limit == 0 { u32::MAX } else { limit }
}

fn flat_root(
    labels: &Labels<'_>,
    root: AstId,
    limit: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Symbols<FlatSymbol>> {
    let mut limit = effective_limit(limit);
    let mut to_visit: Vec<(AstId, JsValue)> = vec![(root, JsValue::String(String::new()))];
    let mut next = 0;
    let mut out = Symbols {
        symbols: Vec::new(),
        limit_exceeded: false,
    };
    while next < to_visit.len() {
        if next.is_multiple_of(POLL) && cancelled() {
            return None;
        }
        let (node, container) = std::mem::replace(&mut to_visit[next], (root, JsValue::Undefined));
        next += 1;
        match &labels.ast.node(node).kind {
            AstKind::Array { items } => {
                for item in items {
                    to_visit.push((*item, container.clone()));
                }
            }
            AstKind::Object { properties } => {
                for property in properties {
                    let AstKind::Property { key, value } = &labels.ast.node(*property).kind else {
                        continue;
                    };
                    let Some(value) = *value else { continue };
                    if limit > 0 {
                        limit -= 1;
                        let key_value = labels.key_value(*key);
                        let child_container = if container.truthy() {
                            JsValue::String(format!(
                                "{}.{}",
                                container.to_js_string(),
                                key_value.to_js_string()
                            ))
                        } else {
                            key_value
                        };
                        out.symbols.push(FlatSymbol {
                            name: labels.key_label(*key),
                            kind: labels.kind(value),
                            range: labels.range(*property),
                            container_name: container.clone(),
                        });
                        to_visit.push((value, child_container));
                    } else {
                        out.limit_exceeded = true;
                    }
                }
            }
            _ => {}
        }
    }
    Some(out)
}

struct Pending {
    name: String,
    kind: SymbolKind,
    range: Range,
    selection_range: Range,
    detail: Option<String>,
    children: Vec<usize>,
}

fn hierarchical_root(
    labels: &Labels<'_>,
    root: AstId,
    limit: u32,
    cancelled: &dyn Fn() -> bool,
) -> Option<Symbols<HierarchicalSymbol>> {
    let mut limit = effective_limit(limit);
    let mut arena: Vec<Pending> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    // (node, index of the symbol whose children it fills; None = the result list)
    let mut to_visit: Vec<(AstId, Option<usize>)> = vec![(root, None)];
    let mut next = 0;
    let mut limit_exceeded = false;
    while next < to_visit.len() {
        if next.is_multiple_of(POLL) && cancelled() {
            return None;
        }
        let (node, owner) = to_visit[next];
        next += 1;
        match &labels.ast.node(node).kind {
            AstKind::Array { items } => {
                for (index, item) in items.iter().enumerate() {
                    if limit > 0 {
                        limit -= 1;
                        let range = labels.range(*item);
                        let at = arena.len();
                        arena.push(Pending {
                            name: index.to_string(),
                            kind: labels.kind(*item),
                            range,
                            selection_range: range,
                            detail: None,
                            children: Vec::new(),
                        });
                        add_child(&mut arena, &mut roots, owner, at);
                        to_visit.push((*item, Some(at)));
                    } else {
                        limit_exceeded = true;
                    }
                }
            }
            AstKind::Object { properties } => {
                for property in properties {
                    let AstKind::Property { key, value } = &labels.ast.node(*property).kind else {
                        continue;
                    };
                    let Some(value) = *value else { continue };
                    if limit > 0 {
                        limit -= 1;
                        let at = arena.len();
                        arena.push(Pending {
                            name: labels.key_label(*key),
                            kind: labels.kind(value),
                            range: labels.range(*property),
                            selection_range: key
                                .map_or_else(|| labels.range(*property), |key| labels.range(key)),
                            detail: labels.detail(value),
                            children: Vec::new(),
                        });
                        add_child(&mut arena, &mut roots, owner, at);
                        to_visit.push((value, Some(at)));
                    } else {
                        limit_exceeded = true;
                    }
                }
            }
            _ => {}
        }
    }
    Some(Symbols {
        symbols: build(arena, &roots),
        limit_exceeded,
    })
}

fn add_child(arena: &mut [Pending], roots: &mut Vec<usize>, owner: Option<usize>, at: usize) {
    match owner {
        Some(owner) => arena[owner].children.push(at),
        None => roots.push(at),
    }
}

/// The symbol tree from the arena; children always have a larger index than their parent.
fn build(arena: Vec<Pending>, roots: &[usize]) -> Vec<HierarchicalSymbol> {
    let mut built: Vec<Option<HierarchicalSymbol>> = Vec::new();
    built.resize_with(arena.len(), || None);
    for (index, pending) in arena.into_iter().enumerate().rev() {
        let children = pending
            .children
            .iter()
            .filter_map(|child| built[*child].take())
            .collect();
        built[index] = Some(HierarchicalSymbol {
            name: pending.name,
            kind: pending.kind,
            range: pending.range,
            selection_range: pending.selection_range,
            children,
            detail: pending.detail,
        });
    }
    roots
        .iter()
        .filter_map(|root| built[*root].take())
        .collect()
}

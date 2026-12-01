//! Port of `parser/ast-converter.js`.

use super::index::{Index, NONE, Source, SourceId};
use super::{Ast, AstId, AstKind, AstNode};
use crate::cst;
use crate::doc::YamlDocument;
use crate::js::JsString;
use crate::nodes::{Node, NodeKind, NodeRange, Pair, ScalarValue};
use crate::fx_hash::FxHashMap;
use text_size::TextSize;

/// `aliasDepth.maxRefCount`: how many aliases may be open (expanding) at once; deeper aliases are not converted.
pub const MAX_REF_COUNT: u32 = 1000;

/// Not upstream: the most nodes one document's conversion creates. Upstream only limits the depth of alias
/// expansion, so a "billion laughs" document makes it allocate until the process dies; here an alias is treated as
/// beyond the depth limit (not converted) once the arena is this big. See docs/DIFFERENCES.md.
pub const MAX_AST_NODES: usize = 2_000_000;

/// Not upstream: the most nested conversion calls (collections, pairs and aliases) before an alias is not
/// converted. Without it alias depth times composer nesting could exhaust the stack; where upstream overflows
/// its JS stack (and `parse()` throws) this returns a tree. Far beyond what a real document needs (alias cycles
/// reach about 2,000 to 3,000).
pub const MAX_LEVELS: u32 = 6000;

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// `toOffsetLength(range)`: `[range[0], range[1] - range[0]]`.
fn to_offset_length(range: NodeRange) -> (u32, u32) {
    (
        to_u32(range.start_usize()),
        to_u32(range.value_end_usize().saturating_sub(range.start_usize())),
    )
}

/// Byte length of the character that ends at `end` (upstream drops one UTF-16 unit, normally a `\n`; a dropped
/// astral character leaves half a surrogate pair there, which bytes cannot hold, so the whole character goes).
fn last_char_len(text: &str, end: usize) -> usize {
    text.get(..end)
        .and_then(|t| t.chars().next_back())
        .map_or(1, char::len_utf8)
}

/// `toFixedOffsetLength(range, lineCounter)`: offset and length, one character shorter when the range spans lines
/// and ends where it includes the line break. `lines` is `None` when yls's parser got no line counter
/// (`isLastLineEmpty`): upstream's counter is then empty and every position is on line 0. `lines` is the
/// parser's own table (`cst::ParseResult::line_starts`, `Parser.onNewLine`).
fn to_fixed_offset_length(
    start: usize,
    end: usize,
    lines: Option<&[usize]>,
    text: &str,
) -> (u32, u32) {
    let mut length = end.saturating_sub(start);
    if let Some(lc) = lines {
        let s = cst::line_pos(lc, start);
        let e = cst::line_pos(lc, end);
        // -1 as range may include '\n'
        if s.0 != e.0 && (lc.len() != e.0 || e.1 == 1) {
            length = length.saturating_sub(last_char_len(text, end));
        }
    }
    (to_u32(start), to_u32(length))
}

/// `collectFlowMapRange(node)`: the range of a flow map that has none, from its pairs. Upstream starts at
/// `MAX_SAFE_INTEGER` and 0, so a map without pairs gets a huge negative length; here both saturate to the
/// extremes of the offset type. The composer always sets a range, so only a hand-built node reaches this.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn collect_flow_map_range(pairs: &[Pair]) -> (usize, usize) {
    let mut start = usize::MAX;
    let mut end = 0;
    for p in pairs {
        if p.key.range.start_usize() <= start {
            start = p.key.range.start_usize();
        }
        if let Some(v) = &p.value
            && v.range.end_usize() >= end
        {
            end = v.range.end_usize();
        }
    }
    (start, end)
}

/// `SingleYAMLDocument.updateFromInternalDocument`: `convertAST(null, doc.contents, doc, lineCounter)`.
pub(crate) fn convert_document(doc: &YamlDocument, text: &str, lines: Option<&[usize]>) -> Ast {
    let Some(contents) = &doc.contents else {
        return Ast::default();
    };
    let index = Index::build(contents);
    let mut conv = Converter {
        text,
        lines,
        index: &index,
        ast: Ast {
            nodes: Vec::with_capacity(index.src.len()),
            root: None,
            levels_exceeded: false,
        },
        depth: 0,
        levels: 0,
        cache: FxHashMap::default(),
    };
    let root = conv.convert_ast(None, 0);
    conv.ast.root = root;
    conv.ast
}

/// `aliasDepth` (`currentRefDepth`, `aliasResolutionCache`) and the arguments upstream passes along.
struct Converter<'a, 't> {
    text: &'t str,
    lines: Option<&'t [usize]>,
    index: &'t Index<'a>,
    ast: Ast,
    depth: u32,
    levels: u32,
    /// `aliasResolutionCache`, by the alias's index; the value may be `undefined` upstream too.
    cache: FxHashMap<u32, Option<AstId>>,
}

impl<'a> Converter<'a, '_> {
    fn add(&mut self, parent: Option<AstId>, src: u32, at: (u32, u32), kind: AstKind) -> AstId {
        self.ast.push(AstNode {
            kind,
            offset: TextSize::new(at.0),
            length: TextSize::new(at.1),
            parent,
            source: SourceId(src),
            custom_tag_return_type: None,
        })
    }

    fn node(&self, idx: u32) -> &'a Node {
        match self.index.src[idx as usize] {
            Source::Node(n) => n,
            Source::Pair(_) => unreachable!("index {idx} is a pair"),
        }
    }

    /// `convertAST(parent, node, doc, lineCounter)` for a node (pairs go straight to `convert_pair`).
    fn convert_ast(&mut self, parent: Option<AstId>, idx: u32) -> Option<AstId> {
        let node = self.node(idx);
        self.levels += 1;
        let result = match &node.kind {
            NodeKind::Map(_) => Some(self.convert_map(node, parent, idx)),
            NodeKind::Seq(_) | NodeKind::PairSeq(_) => Some(self.convert_seq(node, parent, idx)),
            NodeKind::Scalar(_) => Some(self.convert_scalar(node, parent, idx)),
            NodeKind::Alias(_)
                if self.depth < MAX_REF_COUNT
                    && self.levels < MAX_LEVELS
                    && self.ast.len() < MAX_AST_NODES =>
            {
                self.convert_alias(node, parent, idx)
            }
            NodeKind::Alias(_) => {
                // Not the alias-depth limit (upstream has that too) but the stack: upstream would have overflowed.
                if self.depth < MAX_REF_COUNT && self.levels >= MAX_LEVELS {
                    self.ast.levels_exceeded = true;
                }
                None
            }
        };
        self.levels -= 1;
        if let Some(r) = result {
            // upstream assigns this to an alias's result too, with the alias's own (undefined) value
            self.ast.node_mut(r).custom_tag_return_type = node.custom_tag_return_type;
        }
        result
    }

    /// `convertMap`
    fn convert_map(&mut self, node: &'a Node, parent: Option<AstId>, idx: u32) -> AstId {
        let NodeKind::Map(map) = &node.kind else {
            unreachable!("convert_map on a non-map");
        };
        // upstream: `node.flow && !node.range ? collectFlowMapRange(node) : node.range`; the composer sets every range
        let at = to_fixed_offset_length(
            node.range.start_usize(),
            node.range.value_end_usize(),
            self.lines,
            self.text,
        );
        let result = self.add(
            parent,
            idx,
            at,
            AstKind::Object {
                properties: Vec::with_capacity(map.items.len()),
            },
        );
        let mut pair_idx = idx + 1;
        for pair in &map.items {
            let p = self.convert_pair(result, pair, pair_idx);
            if let AstKind::Object { properties } = &mut self.ast.node_mut(result).kind {
                properties.push(p);
            }
            pair_idx += self.index.size[pair_idx as usize];
        }
        result
    }

    /// `convertPair`
    fn convert_pair(&mut self, parent: AstId, pair: &'a Pair, idx: u32) -> AstId {
        self.levels += 1;
        let key_idx = idx + 1;
        let key_range = pair.key.range;
        let range_start = key_range.start_usize();
        let mut range_end = key_range.value_end_usize();
        let value_idx = key_idx + self.index.size[key_idx as usize];
        if let Some(v) = &pair.value {
            range_end = v.range.value_end_usize();
        }
        // Pair does not return a range using the key/value ranges to fake one.
        let at = to_fixed_offset_length(range_start, range_end, self.lines, self.text);
        let result = self.add(
            Some(parent),
            idx,
            at,
            AstKind::Property {
                key: None,
                value: None,
            },
        );
        let key = if let NodeKind::Alias(a) = &pair.key.kind {
            // the alias key is a string node whose parent is the object, not the property
            let at = to_offset_length(key_range);
            Some(self.add(
                Some(parent),
                key_idx,
                at,
                AstKind::String(JsString::Valid(a.source.clone())),
            ))
        } else {
            self.convert_ast(Some(result), key_idx)
        };
        let value = if pair.value.is_some() {
            self.convert_ast(Some(result), value_idx)
        } else {
            None
        };
        self.levels -= 1;
        self.ast.node_mut(result).kind = AstKind::Property { key, value };
        result
    }

    /// `convertSeq`: only nodes become items, so the pairs of a `!!pairs` or `!!omap` sequence do not.
    fn convert_seq(&mut self, node: &'a Node, parent: Option<AstId>, idx: u32) -> AstId {
        let at = to_offset_length(node.range);
        let result = self.add(parent, idx, at, AstKind::Array { items: Vec::new() });
        if let NodeKind::Seq(seq) = &node.kind {
            let mut item_idx = idx + 1;
            for _ in &seq.items {
                let converted = self.convert_ast(Some(result), item_idx);
                // due to recursion protection, convertAST may return undefined
                if let Some(c) = converted
                    && let AstKind::Array { items } = &mut self.ast.node_mut(result).kind
                {
                    items.push(c);
                }
                item_idx += self.index.size[item_idx as usize];
            }
        }
        result
    }

    /// `convertScalar`
    fn convert_scalar(&mut self, node: &'a Node, parent: Option<AstId>, idx: u32) -> AstId {
        let NodeKind::Scalar(scalar) = &node.kind else {
            unreachable!("convert_scalar on a non-scalar");
        };
        let at = to_offset_length(node.range);
        let source = || {
            scalar
                .source
                .clone()
                .unwrap_or(JsString::Valid(String::new()))
        };
        let kind = match &scalar.value {
            ScalarValue::Null => AstKind::Null,
            ScalarValue::String(s) => AstKind::String(JsString::Valid(s.clone())),
            ScalarValue::LoneSurrogateString(u) => AstKind::String(JsString::Lone(u.clone())),
            ScalarValue::Bool(b) => AstKind::Boolean {
                value: *b,
                source: source(),
            },
            ScalarValue::Number(n) => AstKind::Number {
                value: *n,
                is_integer: n.is_finite() && n.fract() == 0.0,
            },
            // fail safe converting, we need to return some node anyway
            ScalarValue::Undefined
            | ScalarValue::Binary(_)
            | ScalarValue::Timestamp(_)
            | ScalarValue::MergeKey => AstKind::String(source()),
        };
        self.add(parent, idx, at, kind)
    }

    /// `convertAlias`
    fn convert_alias(&mut self, node: &'a Node, parent: Option<AstId>, idx: u32) -> Option<AstId> {
        if let Some(&cached) = self.cache.get(&idx) {
            return cached;
        }
        self.depth += 1;
        let target = self.index.alias_target[idx as usize];
        let ans = if target == NONE {
            let NodeKind::Alias(a) = &node.kind else {
                unreachable!("convert_alias on a non-alias");
            };
            let at = to_offset_length(node.range);
            Some(self.add(
                parent,
                idx,
                at,
                AstKind::String(JsString::Valid(a.source.clone())),
            ))
        } else {
            self.convert_ast(parent, target)
        };
        self.depth -= 1;
        self.cache.insert(idx, ans);
        ans
    }
}

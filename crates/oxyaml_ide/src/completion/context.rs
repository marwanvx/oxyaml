//! Cursor selection over the composed YAML nodes and the temporary edits used for schema matching.

use std::{borrow::Cow, ptr};

use oxyaml_syntax::{
    Ast, LineCol, Node, NodeKind, NodeRange, Pair, ScalarValue, Source, YamlDocument, js_trim,
};

use crate::doc_text::{Range, Text, to_size};

pub(super) struct CompletionContext<'a> {
    text: Text<'a>,
    line_content: &'a str,
    pub(super) overwrite_range: Range,
    pub(super) existing_key_text: &'a str,
    pub(super) array_prefix_indentation: &'static str,
}

pub(super) struct CompletionObject<'a> {
    pub(super) node: Option<&'a Node>,
    pub(super) parent: Option<Source<'a>>,
    pub(super) original: Option<&'a Node>,
    pub(super) original_is_empty: bool,
    pub(super) current_property: Option<&'a Pair>,
    pub(super) properties: Vec<&'a Pair>,
}

impl CompletionObject<'_> {
    pub(super) fn indent_compensation(&self, context: &CompletionContext<'_>) -> String {
        let text = context.text;
        let mut compensation = String::new();
        if self.properties.len() <= 1
            && !js_trim(context.overwrite_line()).is_empty()
            && matches!(
                self.parent,
                Some(Source::Node(Node {
                    kind: NodeKind::Seq(_),
                    ..
                }))
            )
            && let Some(node) = self.node
            && let Some(dash) = text.text()[..usize::from(node.range.start)].rfind('-')
        {
            compensation.push(' ');
            let overwritten = context
                .overwrite_range
                .end
                .col
                .saturating_sub(context.overwrite_range.start.col)
                as usize;
            let end = usize::from(node.range.value_end);
            let bytes = match text.unit() {
                oxyaml_syntax::ColumnUnit::Utf8 => {
                    let mut b = end.saturating_sub(overwritten);
                    while !text.text().is_char_boundary(b) {
                        b -= 1;
                    }
                    b
                }
                oxyaml_syntax::ColumnUnit::Utf16 => {
                    let target = text
                        .line_index()
                        .utf16_offset(end)
                        .saturating_sub(overwritten);
                    text.line_index().byte_at_utf16(text.text(), target)
                }
            };
            compensation.push_str(text.text().get(dash + 1..bytes).unwrap_or_default());
        }
        compensation.push_str(context.array_prefix_indentation);
        compensation
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Item(usize),
    Key,
    Value,
}

#[derive(Default, Clone, PartialEq, Eq)]
struct Path(Vec<Step>);

impl Path {
    fn parent(&self) -> Option<Self> {
        let (_, parent) = self.0.split_last()?;
        Some(Self(parent.to_vec()))
    }

    fn child(&self, step: Step) -> Self {
        let mut path = self.clone();
        path.0.push(step);
        path
    }

    fn get<'a>(&self, root: &'a Node) -> Option<Source<'a>> {
        let mut current = Source::Node(root);
        for &step in &self.0 {
            current = match (current, step) {
                (Source::Pair(pair), Step::Key) => Source::Node(&pair.key),
                (Source::Pair(pair), Step::Value) => Source::Node(pair.value.as_ref()?),
                (Source::Node(node), Step::Item(i)) => match &node.kind {
                    NodeKind::Map(map) => Source::Pair(map.items.get(i)?),
                    NodeKind::Seq(seq) => Source::Node(seq.items.get(i)?),
                    NodeKind::PairSeq(seq) => Source::Pair(seq.items.get(i)?),
                    _ => return None,
                },
                _ => return None,
            };
        }
        Some(current)
    }

    fn node<'a>(&self, root: &'a Node) -> Option<&'a Node> {
        match self.get(root)? {
            Source::Node(node) => Some(node),
            Source::Pair(_) => None,
        }
    }

    fn node_mut<'a>(&self, root: &'a mut Node) -> Option<&'a mut Node> {
        let mut node = root;
        let mut steps = self.0.iter();
        while let Some(&step) = steps.next() {
            let Step::Item(i) = step else { return None };
            let pair = match &mut node.kind {
                NodeKind::Map(map) => map.items.get_mut(i)?,
                NodeKind::PairSeq(seq) => seq.items.get_mut(i)?,
                NodeKind::Seq(seq) => {
                    node = seq.items.get_mut(i)?;
                    continue;
                }
                _ => return None,
            };
            node = match steps.next()? {
                Step::Key => &mut pair.key,
                Step::Value => pair.value.as_mut()?,
                Step::Item(_) => return None,
            };
        }
        Some(node)
    }
}

fn visit(source: Source<'_>, path: &mut Path, visitor: &mut impl FnMut(&Path, &Node) -> bool) {
    match source {
        Source::Node(node) => {
            if !visitor(path, node) {
                return;
            }
            let pairs = match &node.kind {
                NodeKind::Map(map) => &map.items,
                NodeKind::PairSeq(seq) => &seq.items,
                NodeKind::Seq(seq) => {
                    for (i, item) in seq.items.iter().enumerate() {
                        path.0.push(Step::Item(i));
                        visit(Source::Node(item), path, visitor);
                        path.0.pop();
                    }
                    return;
                }
                _ => return,
            };
            for (i, pair) in pairs.iter().enumerate() {
                path.0.push(Step::Item(i));
                visit(Source::Pair(pair), path, visitor);
                path.0.pop();
            }
        }
        Source::Pair(pair) => {
            path.0.push(Step::Key);
            visit(Source::Node(&pair.key), path, visitor);
            path.0.pop();
            if let Some(value) = &pair.value {
                path.0.push(Step::Value);
                visit(Source::Node(value), path, visitor);
                path.0.pop();
            }
        }
    }
}

/// `SingleYAMLDocument.getNodeFromPosition` (yaml-documents.js).
fn node_from_position(root: &Node, offset: usize, suffix_spaces: Option<usize>) -> Option<Path> {
    let mut selected = None;
    visit(
        Source::Node(root),
        &mut Path::default(),
        &mut |path, node| {
            let range = node.range;
            let contains =
                usize::from(range.start) <= offset && offset <= usize::from(range.value_end);
            let null_at_line_end = suffix_spaces
                .is_some_and(|spaces| is_null(node) && offset + spaces == usize::from(range.end));
            if contains || null_at_line_end {
                selected = Some(path.clone());
                true
            } else {
                false
            }
        },
    );
    selected
}

/// `SingleYAMLDocument.findClosestNode` (yaml-documents.js).
fn find_closest_node(
    root: &Node,
    doc_range: NodeRange,
    text: Text<'_>,
    offset: usize,
    indentation: usize,
) -> Option<Path> {
    let mut distance = usize::from(doc_range.end);
    let mut max_start = usize::from(doc_range.start);
    let mut closest = None;
    visit(
        Source::Node(root),
        &mut Path::default(),
        &mut |path, node| {
            let start = usize::from(node.range.start);
            if start >= max_start
                && let Some(diff) = offset.checked_sub(usize::from(node.range.value_end))
                && diff <= distance
            {
                distance = diff;
                max_start = start;
                closest = Some(path.clone());
            }
            true
        },
    );

    let position = text.position_at(offset);
    let line_start = text.line_start(position.line as usize);
    if text.text()[line_start..offset]
        .bytes()
        .all(|b| matches!(b, b' ' | b'\t'))
        && !closest
            .as_ref()
            .and_then(|path| path.node(root))
            .is_some_and(is_null)
    {
        return Some(proper_parent_by_indentation(
            root,
            text,
            position.col as usize,
            indentation,
            closest,
        ));
    }
    closest
}

/// `SingleYAMLDocument.getProperParentByIndentation` (yaml-documents.js).
fn proper_parent_by_indentation(
    root: &Node,
    text: Text<'_>,
    indentation: usize,
    configured_indentation: usize,
    closest: Option<Path>,
) -> Path {
    let mut path = closest.unwrap_or_default();
    let mut root_pair = None;
    let mut current_line = "";
    let configured_indentation = if configured_indentation == 0 {
        2
    } else {
        configured_indentation
    };
    loop {
        let parent = path.parent();
        match path.get(root) {
            Some(Source::Node(node)) => {
                let start = text.position_at(node.range.start);
                let line = js_trim(text.line_content(start.line).unwrap_or_default());
                if current_line.is_empty() {
                    current_line = line;
                }
                let mut column = start.col as usize;
                if current_line.starts_with('-')
                    && indentation == configured_indentation
                    && current_line == line
                {
                    column += indentation;
                }
                if column > indentation
                    && let Some(parent) = parent
                {
                    path = parent;
                    continue;
                }
                if column < indentation {
                    for pair in [parent.as_ref(), root_pair.as_ref()].into_iter().flatten() {
                        if matches!(
                            pair.get(root),
                            Some(Source::Pair(Pair { value: Some(_), .. }))
                        ) {
                            return pair.child(Step::Value);
                        }
                    }
                }
                return path;
            }
            Some(Source::Pair(_)) => {
                root_pair = Some(path);
                path = parent.unwrap_or_default();
            }
            None => return path,
        }
    }
}

pub(super) struct SelectedNode<'a> {
    node: Option<Path>,
    found_by_closest: bool,
    position: LineCol,
    offset: usize,
    word: &'a str,
}

impl<'a> CompletionContext<'a> {
    pub(super) fn overwrite_line(&self) -> &'a str {
        self.text
            .line_with_break(self.overwrite_range.start.line as usize)
            .unwrap_or(self.text.text())
    }

    pub(super) fn has_empty_array_property(
        &self,
        object: &CompletionObject<'_>,
        name: &str,
    ) -> bool {
        object.properties.iter().any(|pair| {
            matches!(pair.key.as_scalar().map(|key| &key.value), Some(ScalarValue::String(key)) if key == name)
                && pair.value.as_ref().and_then(Node::as_scalar).is_some_and(|value| !value.value.js_value().truthy())
                && self.text.position_at(pair.key.range.end).line.checked_add(1)
                    == Some(self.overwrite_range.end.line)
        })
    }

    /// Node selection and overwrite range from `YAMLCompletion.doComplete`.
    pub(super) fn detect(
        text: Text<'a>,
        doc: &YamlDocument,
        position: LineCol,
        indentation: usize,
    ) -> (Self, SelectedNode<'a>) {
        let offset = text.offset_at(position);
        let whole_line = text
            .line_with_break(position.line as usize)
            .unwrap_or(text.text());
        let line_start = text.line_start(position.line as usize);
        let cursor = offset.saturating_sub(line_start).min(whole_line.len());
        let (prefix, suffix) = whole_line.split_at(cursor);
        let after = suffix.strip_suffix('\n').unwrap_or(suffix);
        let suffix_spaces =
            (!after.is_empty() && after.bytes().all(|b| b == b' ')).then_some(after.len());
        let found_by_closest = js_trim(whole_line).is_empty();
        let node = doc.contents.as_ref().and_then(|root| {
            if found_by_closest {
                find_closest_node(root, doc.range, text, offset, indentation)
            } else {
                node_from_position(root, offset, suffix_spaces)
            }
        });
        let scalar = doc
            .contents
            .as_ref()
            .and_then(|root| node.as_ref()?.node(root))
            .and_then(|node| Some((node.range, &node.as_scalar()?.value)));
        let word = current_word(text.text(), offset);
        let mut array_prefix_indentation = "";
        let overwrite_range = if suffix_spaces.is_some() {
            let mut start = position;
            if scalar.is_some() && !found_by_closest && js_trim(whole_line) != "-" {
                let partial = unfinished_scalar(prefix);
                start = text.position_at(offset - partial.len());
            }
            Range {
                start,
                end: LineCol {
                    line: position.line,
                    col: text.line_length(position.line),
                },
            }
        } else if let Some((range, _)) = scalar.filter(|(_, value)| is_text_null(value)) {
            let mut start = text.position_at(range.start);
            let mut end = text.position_at(range.end);
            start.col += 1;
            end.col += 1;
            Range { start, end }
        } else if let Some((range, _)) = scalar.filter(|(range, value)| {
            // yls#1377: an empty quoted string is replaced whole, quotes included.
            value.js_value().truthy()
                || (matches!(value, ScalarValue::String(s) if s.is_empty())
                    && range.value_end > range.start)
        }) {
            Range {
                start: text.position_at(range.start),
                end: text.position_at(range.value_end),
            }
        } else if matches!(scalar, Some((_, ScalarValue::Null))) && word == "-" {
            array_prefix_indentation = " ";
            Range {
                start: position,
                end: position,
            }
        } else {
            let mut start = offset - word.len();
            if start > 0 && text.text().as_bytes()[start - 1] == b'"' {
                start -= 1;
            }
            Range {
                start: text.position_at(start),
                end: position,
            }
        };
        let existing_key_text = text.get_text(
            text.offset_at(overwrite_range.start),
            text.offset_at(overwrite_range.end),
        );
        let line_content = whole_line.strip_suffix('\n').unwrap_or(whole_line);
        (
            Self {
                text,
                line_content,
                overwrite_range,
                existing_key_text,
                array_prefix_indentation,
            },
            SelectedNode {
                node,
                found_by_closest,
                position,
                offset,
                word,
            },
        )
    }

    /// The AST edits performed by `YAMLCompletion.doComplete` before collecting items.
    #[allow(
        clippy::too_many_lines,
        reason = "keeps the oracle's node selection branches in order"
    )]
    pub(super) fn prepare(
        &self,
        doc: &'a YamlDocument,
        selection: SelectedNode<'a>,
    ) -> Option<PreparedDocument<'a>> {
        let text = self.text;
        let SelectedNode {
            mut node,
            mut found_by_closest,
            position,
            offset,
            word,
        } = selection;
        let mut contents = doc.contents.as_ref().map(Cow::Borrowed);
        if node.is_none() {
            if let Some(root) = contents
                .as_deref()
                .filter(|root| root.as_scalar().is_none())
            {
                node = find_closest_node(root, doc.range, text, offset, 2);
                found_by_closest = true;
            } else {
                let end = to_size(offset.saturating_add(1).min(text.text().len()));
                contents = Some(Cow::Owned(Node::mapping(
                    NodeRange {
                        start: to_size(offset),
                        value_end: end,
                        end,
                    },
                    Vec::new(),
                )));
                node = Some(Path::default());
            }
        }
        let Some(mut original) = node else {
            return Some(PreparedDocument {
                contents: contents?,
                ast: &doc.ast,
                target: None,
                original: None,
                original_is_empty: false,
                ignore_scalars: false,
                current_property: None,
                detached: None,
            });
        };
        let root = contents.as_mut()?;
        let selected = original.node(root)?;
        let original_ignores_scalars =
            is_null(selected) || matches!(selected.kind, NodeKind::Seq(_));
        let original_is_empty = is_null(selected)
            || matches!(&selected.kind, NodeKind::Map(map) if map.items.is_empty());
        let mut target = original.clone();
        let mut current_property = None;
        let mut detached = None;
        let mut original_replaced = false;
        let whitespace = js_trim(self.line_content).is_empty();
        let after_dash = text.text().as_bytes().get(offset.wrapping_sub(1)) == Some(&b'-');
        if self.line_content.is_empty() {
            target = Path::default();
        } else if let Some(parent) = original.parent() {
            if let Some(scalar) = selected.as_scalar() {
                let truthy = scalar.value.js_value().truthy();
                let null = matches!(scalar.value, ScalarValue::Null);
                match parent.get(root)? {
                    Source::Pair(pair) => {
                        let map_path = parent.parent()?;
                        if original.0.last() == Some(&Step::Key) {
                            if truthy {
                                target = map_path;
                                current_property = Some(parent);
                            } else if null {
                                target = parent;
                            }
                        } else if (truthy && whitespace)
                            || (null
                                && found_by_closest
                                && contains_empty_pair(map_path.node(root)?))
                        {
                            target = map_path;
                        } else if (truthy && !self.line_content.contains(':'))
                            || (null
                                && position.line != text.position_at(pair.key.range.start).line
                                && position.col > text.position_at(pair.key.range.start).col)
                        {
                            let map = temp_object(word, selected.range);
                            if truthy
                                && matches!(root.kind, NodeKind::Seq(_) | NodeKind::PairSeq(_))
                            {
                                // The root sequence's indexOf(pair) can't find a pair inside an item map.
                                detached = Some(DetachedObject::PartialKey(map));
                            } else {
                                let index = map_property_index(map_path.node(root)?, pair)?;
                                let NodeKind::Map(parent_map) =
                                    &mut map_path.node_mut(root.to_mut())?.kind
                                else {
                                    return None;
                                };
                                parent_map.items.get_mut(index)?.value = Some(map);
                                target = map_path.child(Step::Item(index)).child(Step::Value);
                                original_replaced = target == original;
                                current_property = Some(target.child(Step::Item(0)));
                            }
                        } else if null && position.col == text.position_at(pair.key.range.start).col
                        {
                            target = map_path;
                        }
                    }
                    Source::Node(Node {
                        kind: NodeKind::Seq(_),
                        ..
                    }) => {
                        if null || (truthy && !whitespace) {
                            let map = temp_object(
                                if null && after_dash { "" } else { word },
                                selected.range,
                            );
                            let delete = sequence_index(&scalar.value);
                            let NodeKind::Seq(seq) = &mut parent.node_mut(root.to_mut())?.kind
                            else {
                                return None;
                            };
                            if let Some(index) = delete.filter(|i| *i < seq.items.len()) {
                                seq.items.remove(index);
                                if let Some(Step::Item(selected)) = original.0.last_mut() {
                                    original_replaced = *selected == index;
                                    *selected -= usize::from(*selected > index);
                                }
                            }
                            target = parent.child(Step::Item(seq.items.len()));
                            seq.items.push(map);
                        } else if truthy {
                            target = parent;
                        }
                    }
                    Source::Node(_) => {}
                }
            }
        } else {
            match &selected.kind {
                NodeKind::Scalar(_) => {
                    let map = temp_object(word, selected.range);
                    *root = Cow::Owned(map);
                    original_replaced = true;
                    current_property = Some(Path::default().child(Step::Item(0)));
                }
                NodeKind::Map(map) => {
                    if let Some(index) = map.items.iter().rposition(|pair| {
                        pair.value
                            .as_ref()
                            .is_some_and(|value| usize::from(value.range.start) == offset + 1)
                    }) {
                        target = target.child(Step::Item(index)).child(Step::Value);
                    }
                }
                NodeKind::Seq(_) if !after_dash => detached = Some(DetachedObject::ArrayItems),
                _ => {}
            }
        }
        Some(PreparedDocument {
            contents: contents?,
            ast: &doc.ast,
            target: Some(target),
            original: (!original_replaced).then_some(original),
            original_is_empty,
            ignore_scalars: js_trim(self.overwrite_line()).is_empty() && original_ignores_scalars,
            current_property,
            detached,
        })
    }
}

/// AST identities for completion are source nodes. Resolved aliases can have the same source as their anchors.
pub(super) fn same_source(left: Source<'_>, right: Source<'_>) -> bool {
    match (left, right) {
        (Source::Node(a), Source::Node(b)) => ptr::eq(a, b),
        (Source::Pair(a), Source::Pair(b)) => ptr::eq(a, b),
        _ => false,
    }
}

pub(super) struct PreparedDocument<'a> {
    contents: Cow<'a, Node>,
    ast: &'a Ast,
    target: Option<Path>,
    original: Option<Path>,
    original_is_empty: bool,
    pub(super) ignore_scalars: bool,
    current_property: Option<Path>,
    detached: Option<DetachedObject>,
}

pub(super) enum ValueTarget<'a> {
    None,
    Root,
    Node { node: &'a Node, key: Option<String> },
}

enum DetachedObject {
    ArrayItems,
    PartialKey(Node),
}

impl PreparedDocument<'_> {
    pub(super) fn ast(&self, text: &str) -> Cow<'_, Ast> {
        match &self.contents {
            Cow::Borrowed(_) => Cow::Borrowed(self.ast),
            Cow::Owned(contents) => Cow::Owned(Ast::from_contents(contents, text)),
        }
    }

    pub(super) fn sources(&self) -> Vec<Source<'_>> {
        self.contents.sources()
    }

    pub(super) fn value_target(&self, cursor: usize) -> ValueTarget<'_> {
        if self.detached.is_some() {
            return ValueTarget::None;
        }
        let root = &self.contents;
        let Some(mut path) = self.target.clone() else {
            return ValueTarget::Root;
        };
        let Some(mut target) = path.get(root) else {
            return ValueTarget::Root;
        };
        if matches!(target, Source::Node(node) if node.as_scalar().is_some()) {
            let Some(parent) = path.parent() else {
                return ValueTarget::Root;
            };
            path = parent;
            let Some(parent) = path.get(root) else {
                return ValueTarget::Root;
            };
            target = parent;
        }
        let mut key = None;
        if let Source::Pair(pair) = target {
            if let Some(value) = &pair.value
                && cursor
                    > usize::from(value.range.start).saturating_add(usize::from(value.range.end))
            {
                return ValueTarget::None;
            }
            key = pair
                .key
                .as_scalar()
                .map(|key| key.value.js_value().to_js_string());
            let Some(parent) = path.parent().and_then(|path| path.get(root)) else {
                return ValueTarget::None;
            };
            target = parent;
        }
        if let Source::Node(node) = target
            && (key.is_some() || matches!(node.kind, NodeKind::Seq(_)))
        {
            ValueTarget::Node { node, key }
        } else {
            ValueTarget::None
        }
    }

    pub(super) fn object(&self) -> Option<CompletionObject<'_>> {
        let root = &self.contents;
        let target_path = self.target.as_ref()?;
        let target = target_path.node(root)?;
        let node = match &self.detached {
            Some(DetachedObject::ArrayItems) => None,
            Some(DetachedObject::PartialKey(node)) => Some(node),
            None => Some(target),
        };
        let properties: Vec<&Pair> = match node.map_or(&target.kind, |node| &node.kind) {
            NodeKind::Map(map) => map.items.iter().collect(),
            NodeKind::Seq(seq) if node.is_none() => seq
                .items
                .iter()
                .filter_map(|item| match &item.kind {
                    NodeKind::Map(map) => Some(&map.items),
                    _ => None,
                })
                .flatten()
                .collect(),
            _ => return None,
        };
        let current_property = if matches!(self.detached, Some(DetachedObject::PartialKey(_))) {
            properties.first().copied()
        } else {
            self.current_property
                .as_ref()
                .and_then(|path| match path.get(root) {
                    Some(Source::Pair(pair)) => Some(pair),
                    _ => None,
                })
        };
        Some(CompletionObject {
            node,
            parent: if self.detached.is_none() {
                target_path.parent().and_then(|path| path.get(root))
            } else {
                None
            },
            original: self.original.as_ref().and_then(|path| path.node(root)),
            original_is_empty: self.original_is_empty,
            current_property,
            properties,
        })
    }
}

/// `YAMLMap.set` uses the first matching key, even when the YAML has duplicate keys.
fn map_property_index(node: &Node, pair: &Pair) -> Option<usize> {
    let NodeKind::Map(map) = &node.kind else {
        return None;
    };
    map.items.iter().position(|candidate| {
        ptr::eq(candidate, pair)
            || pair
                .key
                .as_scalar()
                .zip(candidate.key.as_scalar())
                .is_some_and(|(key, other)| key.value.js_strict_eq(&other.value))
    })
}

fn is_text_null(value: &ScalarValue) -> bool {
    matches!(value, ScalarValue::String(text) if text == "null")
}

fn is_null(node: &Node) -> bool {
    matches!(
        node.as_scalar().map(|scalar| &scalar.value),
        Some(ScalarValue::Null)
    )
}

fn contains_empty_pair(node: &Node) -> bool {
    let NodeKind::Map(map) = &node.kind else {
        return false;
    };
    let [pair] = map.items.as_slice() else {
        return false;
    };
    matches!(pair.key.as_scalar().map(|scalar| &scalar.value), Some(ScalarValue::String(s)) if s.is_empty())
        && pair
            .value
            .as_ref()
            .and_then(Node::as_scalar)
            .is_some_and(|s| !s.value.js_value().truthy())
}

/// `YAMLCompletion.createTempObjNode` shares the original range across the map, key and value.
fn temp_object(word: &str, range: NodeRange) -> Node {
    Node::mapping(
        range,
        vec![Pair {
            key: Node::scalar(range, ScalarValue::String(word.to_owned())),
            value: Some(Node::scalar(range, ScalarValue::Null)),
        }],
    )
}

fn sequence_index(value: &ScalarValue) -> Option<usize> {
    let number = match value {
        ScalarValue::Number(n) => *n,
        ScalarValue::String(s) if !s.is_empty() && js_trim(s).is_empty() => 0.0,
        ScalarValue::String(s) => js_trim(s).parse().ok()?,
        _ => return None,
    };
    if number >= 0.0 && number.fract() == 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(number as usize)
    } else {
        None
    }
}

fn unfinished_scalar(prefix: &str) -> &str {
    if !prefix.contains(':') {
        return prefix.trim_start_matches(|ch| oxyaml_syntax::is_js_space(ch) || ch == '-');
    }
    for (index, _) in prefix.match_indices(':') {
        let rest = &prefix[index + 1..];
        if let Some(value) = rest.strip_prefix([' ', '\t'])
            && !value.starts_with(": ")
            && !value.starts_with(":\t")
        {
            return value;
        }
    }
    ""
}

fn current_word(text: &str, offset: usize) -> &str {
    text[..offset]
        .rsplit([
            ' ', '\t', '\n', '\r', '\u{000b}', '"', ':', '{', '[', ',', ']', '}',
        ])
        .next()
        .unwrap_or_default()
}

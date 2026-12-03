//! The frozen, shared schema: the resolved arena plus read access for the validator, and `ResolvedSchema.getSection`.

use crate::arena::{Arena, ArrRef, Map, SchemaRef, Val};

/// A resolved schema document. Immutable and shared as `Arc<Schema>` between worker threads.
///
/// Keywords are stored as yls leaves them after `resolveSchemaContent`: `$ref` already merged into the referencing
/// node (sub-objects shared by index), plus the keys yls adds (`url`, `_baseUri`, `_sourceUri`, `_schemaDraft`, `_$ref`).
/// The validator reads every keyword it needs (`type`, `enum`, `const`, `properties`, `items`, `allOf`, ...) through
/// [`Node`]; a typed layer on top of it belongs to the validator port.
#[derive(Debug)]
pub struct Schema {
    arena: Arena,
    root: Val,
}

/// What a subschema position holds: a schema object or a boolean schema (yls `asSchema`: `true` is `{}`, `false` is `{not: {}}`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Schema(SchemaRef),
    Always,
    Never,
}

impl Schema {
    pub(crate) fn new(arena: Arena, root: Val) -> Self {
        Schema { arena, root }
    }

    /// The root schema value: an object, or a boolean for `true`/`false` documents.
    #[must_use]
    pub fn root(&self) -> &Val {
        &self.root
    }

    /// The root as a [`Section`] (`None` when the document is neither an object nor a boolean).
    #[must_use]
    pub fn root_section(&self) -> Option<Section> {
        self.as_section(&self.root)
    }

    /// A truthy `schemaSequence[index]`, as selected by `finalizeResolvedSchema`.
    #[must_use]
    pub fn sequence_item(&self, index: usize) -> Option<&Val> {
        let Section::Schema(root) = self.root_section()? else {
            return None;
        };
        let Val::Arr(items) = self.node(root).get("schemaSequence")? else {
            return None;
        };
        self.arena
            .arr(*items)
            .get(index)
            .filter(|item| item.truthy())
    }

    #[must_use]
    pub fn arena(&self) -> &Arena {
        &self.arena
    }

    #[must_use]
    pub fn node(&self, r: SchemaRef) -> Node<'_> {
        Node {
            arena: &self.arena,
            id: r,
        }
    }

    #[must_use]
    pub fn items(&self, r: ArrRef) -> &[Val] {
        self.arena.arr(r)
    }

    /// Render a schema value with JavaScript's JSON key ordering and number formatting.
    #[must_use]
    pub fn stringify_value(&self, value: &Val) -> String {
        crate::validate::json_stringify_val(&self.arena, value)
    }

    /// yls `asSchema`.
    #[must_use]
    pub fn as_section(&self, v: &Val) -> Option<Section> {
        match v {
            Val::Obj(o) => Some(Section::Schema(*o)),
            Val::Bool(true) => Some(Section::Always),
            Val::Bool(false) => Some(Section::Never),
            _ => None,
        }
    }

    /// yls `ResolvedSchema.getSection(path)`. `pattern_matches(pattern, key)` is the JS-regex test of a
    /// `patternProperties` key (the validator port supplies it; this crate has no regex engine yet).
    #[must_use]
    pub fn get_section(
        &self,
        path: &[&str],
        pattern_matches: &dyn Fn(&str, &str) -> bool,
    ) -> Option<Section> {
        let found = self.section_rec(path, &self.root, pattern_matches)?;
        self.as_section(&found)
    }

    fn section_rec(
        &self,
        path: &[&str],
        schema: &Val,
        matches: &dyn Fn(&str, &str) -> bool,
    ) -> Option<Val> {
        let Val::Obj(o) = schema else {
            return if path.is_empty() || matches!(schema, Val::Bool(_)) {
                Some(schema.clone())
            } else {
                None
            };
        };
        let Some((next, rest)) = path.split_first() else {
            return Some(schema.clone());
        };
        let n = self.node(*o);
        if let Some(props) = n.get("properties").filter(|v| v.truthy()) {
            let child = match props {
                Val::Obj(p) => self.arena.get(*p, next).cloned(),
                _ => None,
            };
            return self.section_rec(rest, &child?, matches);
        }
        if let Some(Val::Obj(pp)) = n.get("patternProperties").filter(|v| v.truthy()) {
            for pattern in self.arena.js_keys(*pp) {
                if matches(&pattern, next) {
                    let child = self.arena.get(*pp, &pattern)?.clone();
                    return self.section_rec(rest, &child, matches);
                }
            }
            return None;
        }
        if let Some(ap) = n.get("additionalProperties")
            && matches!(ap, Val::Obj(_) | Val::Null)
        {
            return self.section_rec(rest, &ap.clone(), matches);
        }
        if next.bytes().any(|b| b.is_ascii_digit()) {
            match n.get("items") {
                Some(Val::Arr(a)) => {
                    let digits: String = next.chars().take_while(char::is_ascii_digit).collect();
                    let index = digits.parse::<usize>().ok()?;
                    let item = self
                        .arena
                        .arr(*a)
                        .get(index)
                        .filter(|v| v.truthy())?
                        .clone();
                    return self.section_rec(rest, &item, matches);
                }
                Some(items) if items.truthy() => {
                    return self.section_rec(rest, &items.clone(), matches);
                }
                _ => {}
            }
        }
        None
    }
}

/// Read access to one object node of a [`Schema`].
#[derive(Clone, Copy)]
pub struct Node<'a> {
    arena: &'a Arena,
    id: SchemaRef,
}

impl<'a> Node<'a> {
    #[must_use]
    pub fn id(&self) -> SchemaRef {
        self.id
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&'a Val> {
        self.arena.obj(self.id).get(key)
    }

    #[must_use]
    pub fn get_str(&self, key: &str) -> Option<&'a str> {
        self.get(key).and_then(Val::as_str)
    }

    /// The keys in JS own-property order.
    #[must_use]
    pub fn keys(&self) -> Vec<std::sync::Arc<str>> {
        self.arena.js_keys(self.id)
    }

    #[must_use]
    pub fn map(&self) -> &'a Map {
        self.arena.obj(self.id)
    }

    /// yls sets `_schemaDraft` on a node whose `$schema` names a known draft: 4, 7, 19 (2019-09) or 20 (2020-12).
    #[must_use]
    pub fn schema_draft(&self) -> Option<u8> {
        match self.get("_schemaDraft") {
            Some(Val::Num(n)) => n.as_u64().and_then(|d| u8::try_from(d).ok()),
            _ => None,
        }
    }
}

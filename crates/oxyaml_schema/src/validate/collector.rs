//! `ISchemaCollector`, `SchemaCollector`, `NoOpSchemaCollector` and `IApplicableSchema` of yls `baseValidator.js`.

use std::collections::HashMap;
use std::sync::Arc;

use oxyaml_syntax::{Ast, AstId, TextSize};

use crate::SchemaRef;

/// One schema that applies to an AST node (`IApplicableSchema` of yls `baseValidator.js`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SchemaMatch {
    pub node: AstId,
    /// `None` when the matching schema is a boolean or non-object schema (`asSchema(true/false/"string")`).
    pub schema: Option<SchemaRef>,
    pub inverted: bool,
    /// yls `SchemaCollector` keeps schema objects by reference; `yamlHover.ts` reads their final title after traversal.
    pub closest_title: Option<Arc<str>>,
    /// Distinct per `validateNode` schema object (arena ref or shallow copy in `anyOf`/`oneOf`),
    /// matching JS object reference identity (`!==`) in `isAllSchemasMatched`.
    pub identity: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct SchemaCollector {
    pub schemas: Vec<SchemaMatch>,
    focus_offset: Option<TextSize>,
    exclude: Option<AstId>,
}

impl SchemaCollector {
    pub fn new(focus_offset: Option<TextSize>, exclude: Option<AstId>) -> Self {
        Self {
            schemas: Vec::new(),
            focus_offset,
            exclude,
        }
    }

    /// `include(node)` of yls `SchemaCollector` (kept for parity; `validateNode` does not gate on it).
    #[allow(dead_code)]
    pub fn include(&self, ast: &Ast, node: AstId) -> bool {
        let in_focus = self
            .focus_offset
            .is_none_or(|offset| ast.contains(node, offset, false));
        in_focus && self.exclude != Some(node)
    }

    pub fn new_sub(&self) -> Self {
        Self::new(None, self.exclude)
    }
}

/// Zero-allocation collector for validation (`NoOpSchemaCollector`) vs active collection (`SchemaCollector`).
#[derive(Clone, Debug)]
pub(crate) enum Collector {
    NoOp,
    Active(SchemaCollector),
}

impl Collector {
    pub fn active(focus_offset: Option<TextSize>, exclude: Option<AstId>) -> Self {
        Self::Active(SchemaCollector::new(focus_offset, exclude))
    }

    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub fn new_sub(&self) -> Self {
        match self {
            Self::NoOp => Self::NoOp,
            Self::Active(c) => Self::Active(c.new_sub()),
        }
    }

    pub fn add(&mut self, item: SchemaMatch) {
        if let Self::Active(c) = self {
            c.schemas.push(item);
        }
    }

    pub fn merge(&mut self, other: Self) {
        if let (Self::Active(c), Self::Active(mut o)) = (self, other) {
            c.schemas.append(&mut o.schemas);
        }
    }

    pub fn merge_inverted(&mut self, other: Self) {
        if let (Self::Active(c), Self::Active(o)) = (self, other) {
            for mut m in o.schemas {
                m.inverted = !m.inverted;
                c.schemas.push(m);
            }
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::NoOp => 0,
            Self::Active(c) => c.schemas.len(),
        }
    }

    pub fn slice_from(&self, start: usize) -> &[SchemaMatch] {
        match self {
            Self::NoOp => &[],
            Self::Active(c) => &c.schemas[start..],
        }
    }

    pub fn extend_with_root_identity(
        &mut self,
        matches: &[SchemaMatch],
        cached_root_identity: u32,
        current_root_identity: u32,
    ) {
        if let Self::Active(c) = self {
            c.schemas.extend(matches.iter().map(|m| {
                let mut cloned = m.clone();
                if cloned.identity == cached_root_identity {
                    cloned.identity = current_root_identity;
                }
                cloned
            }));
        }
    }

    pub fn finalize_closest_titles(&mut self, titles: &HashMap<u32, Option<Arc<str>>>) {
        if let Self::Active(c) = self {
            for schema in &mut c.schemas {
                if let Some(title) = titles.get(&schema.identity) {
                    schema.closest_title.clone_from(title);
                }
            }
        }
    }

    pub fn into_schemas(self) -> Vec<SchemaMatch> {
        match self {
            Self::NoOp => Vec::new(),
            Self::Active(c) => c.schemas,
        }
    }
}

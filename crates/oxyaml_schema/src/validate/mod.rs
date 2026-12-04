//! The schema validator: a port of yls's `parser/schemaValidation/` (`baseValidator.js`, `draft04Validator.js`,
//! `draft07Validator.js`, `validatorFactory.js`) over the [`Ast`](oxyaml_syntax::Ast).
//!
//! yls's `BaseValidator` has one subclass per draft that overrides a few methods. Here those methods are the
//! [`DraftHooks`] trait (`drafts.rs`), whose default bodies are the base implementations, so a draft overrides only
//! what its yls class overrides. yls mutates the schema objects it validates (`url`, `closestTitle`), and the problem
//! sources depend on it; that state is kept per [`Validator`] in slots next to the shared, immutable [`Schema`].

// The ports keep yls's function shapes; counts become JS numbers (`usize` as `f64`).
#![allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::format_push_string
)]

mod collector;
mod draft2019;
mod drafts;
mod format;
mod generic;
mod keywords;
mod object;
mod problem;
mod regex;
mod replay;
mod result;
mod uri;
mod value;

use std::collections::HashMap;
use std::sync::Arc;

use oxyaml_syntax::{Ast, AstId, AstKind, AstNode, TextRange, TextSize};

pub use collector::SchemaMatch;
pub use drafts::SchemaDraft;
pub use problem::{
    ERROR_CODE_ENUM_VALUE_MISMATCH, ERROR_CODE_PROPERTY_EXPECTED, ERROR_CODE_UNDEFINED, Problem,
    ProblemData, Severity,
};

pub(crate) use collector::Collector;
pub(crate) use drafts::DraftHooks;
pub(crate) use object::Seen;
pub(crate) use result::ValidationResult as Res;
pub(crate) use value::json_stringify_val;

use regex::RegexCache;
pub use replay::ValidationReplay;
use value::JVal;

use crate::{Schema, SchemaRef, Section, Val};

/// Nesting of `validateNode` calls beyond which validation stops (yls has no limit and overflows the stack).
pub const MAX_DEPTH: usize = 256;
/// Minimum work steps allowed per validator (covers small documents against large schemas); each validated
/// document adds budget proportional to its non-aliased AST node count so large legitimate files never hit the limit.
pub const MAX_STEPS: u64 = 250_000;
/// Additional work steps allowed per schema object (floor) and per non-aliased AST node in each validated document.
const STEPS_PER_NODE: u64 = 256;
/// Extra work charge per combinator memo hit or insert (reflects hashing and cloning results).
const MEMO_OP_COST: u64 = 8;
/// Maximum memoized `(node, schema)` results kept during one document validation.
const MAX_MEMO_ENTRIES: usize = 16_384;
/// Largest result (in problems + evaluated entries + enum values) eligible for memoization.
const MAX_MEMO_COST: u64 = 64;
/// Step charge when a regex hits `fancy-regex`'s backtracking limit (bounds repeated `ReDoS` checks).
const REGEX_BACKTRACK_PENALTY: u64 = 50_000;

/// Schema keywords that recurse into `validate_node`; schemas without any are leaves and skip cycle/memo tracking.
const COMPOUND_KEYWORDS: &[&str] = &[
    "allOf",
    "anyOf",
    "oneOf",
    "not",
    "if",
    "properties",
    "patternProperties",
    "additionalProperties",
    "dependencies",
    "dependentSchemas",
    "propertyNames",
    "unevaluatedProperties",
    "items",
    "prefixItems",
    "additionalItems",
    "contains",
    "unevaluatedItems",
];

/// yls `options` of `validateDocument` (`isKubernetes`, `disableAdditionalProperties`).
#[derive(Clone, Copy, Default, Debug)]
pub struct ValidationOptions {
    pub is_kubernetes: bool,
    pub disable_additional_properties: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Content {
    Ref(SchemaRef),
    /// `asSchema(true)`: `{}`.
    Always,
    /// `asSchema(false)`: `{ not: {} }`.
    Never,
    /// `asSchema("array")`: `{ type: "array" }` (index into [`TYPE_NAMES`]).
    Type(u8),
    /// `asSchema(v)` of any other truthy string or number: `{ type: v }`, which no node matches; the text of `v` is
    /// in [`Slot::bad_type`].
    BadType,
}

const TYPE_NAMES: [&str; 7] = [
    "array", "boolean", "integer", "null", "number", "object", "string",
];

fn type_val(i: u8) -> &'static Val {
    static VALS: std::sync::OnceLock<Vec<Val>> = std::sync::OnceLock::new();
    let vals = VALS.get_or_init(|| TYPE_NAMES.iter().map(|n| Val::Str(Arc::from(*n))).collect());
    &vals[usize::from(i).min(TYPE_NAMES.len() - 1)]
}

/// A schema object as yls sees it: its keywords (shared) and its own mutable `url`/`closestTitle` (`slot`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sch {
    pub content: Content,
    slot: u32,
    pub identity: u32,
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
struct Slot {
    url: Option<Arc<str>>,
    closest_title: Option<Arc<str>>,
    bad_type: Option<Arc<str>>,
    compound: bool,
}

/// Where a validation step is: the node, the schema and its `originalSchema`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Site {
    pub node: AstId,
    pub schema: Sch,
    pub original: Sch,
}

static TRUE: Val = Val::Bool(true);
const TEMP: u32 = 1 << 31;

/// Read access to the keywords of one schema object.
#[derive(Clone, Copy)]
pub(crate) struct Kw<'s> {
    schema: &'s Schema,
    content: Content,
}

impl<'s> Kw<'s> {
    pub fn get(&self, key: &str) -> Option<&'s Val> {
        match self.content {
            Content::Ref(r) => self.schema.node(r).get(key),
            Content::Never if key == "not" => Some(&TRUE),
            Content::Type(i) if key == "type" => Some(type_val(i)),
            Content::BadType if key == "type" => Some(&TRUE),
            _ => None,
        }
    }

    /// The keyword when it is truthy in JS.
    pub fn truthy(&self, key: &str) -> Option<&'s Val> {
        self.get(key).filter(|v| v.truthy())
    }

    /// `isNumber(schema[key])`.
    pub fn num(&self, key: &str) -> Option<f64> {
        match self.get(key) {
            Some(Val::Num(n)) => n.as_f64(),
            _ => None,
        }
    }

    pub fn string(&self, key: &str) -> Option<&'s str> {
        self.get(key).and_then(Val::as_str)
    }

    /// `schema[key] || fallback`: a truthy keyword as its JS string.
    pub fn text(&self, key: &str) -> Option<String> {
        self.truthy(key).map(|v| self.schema.arena().js_string(v))
    }
}

/// Validates the documents of one file against one schema; keeps yls's per-schema state between documents.
#[derive(Clone)]
pub struct Validator<'s> {
    schema: &'s Schema,
    options: ValidationOptions,
    hooks: &'static dyn DraftHooks,
    slot_of: Arc<Vec<u32>>,
    slots: Arc<Vec<Slot>>,
    /// Copies and boolean-schema temporaries: released by [`Ctx::slot_release`].
    temps: Vec<Slot>,
    root_selection: RootSelection,
    root_url: Option<Arc<str>>,
    uri: Option<Arc<str>>,
    regexes: RegexCache,
    steps: u64,
    step_budget: u64,
    limit_hit: bool,
    recorded_changes: usize,
}

#[derive(Clone, Copy)]
enum RootSelection {
    Original,
    Sequence(Option<Section>),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MemoKey {
    node: AstId,
    schema: SchemaRef,
    draft: u8,
    url: Option<Arc<str>>,
    closest_title: Option<Arc<str>>,
    collecting: bool,
}

#[derive(Clone)]
struct MemoValue {
    res: Res,
    matches: Option<(u32, Vec<SchemaMatch>)>,
}

/// What the traversal works on; the hooks of a draft get it.
pub(crate) struct Ctx<'s, 'a> {
    pub schema: &'s Schema,
    pub ast: &'a Ast,
    st: &'a mut Validator<'s>,
    hooks: &'static dyn DraftHooks,
    call_from_auto_complete: bool,
    next_identity: u32,
    depth: usize,
    combinator_depth: usize,
    /// `(node, schema, draft)` frames currently on the call stack (breaks zero-progress recursion cycles).
    active: Vec<(AstId, SchemaRef, u8)>,
    /// Memoized results for repeated `(node, schema)` validations inside combinators.
    memo: HashMap<MemoKey, MemoValue>,
    /// yls hover reads `closestTitle` after traversal, so retain the last value for each shared schema object.
    closest_titles: HashMap<u32, Option<Arc<str>>>,
}

impl<'s> Validator<'s> {
    /// `getValidator(schema._schemaDraft)` and the options of `JSONDocument.validate`.
    #[must_use]
    pub fn new(schema: &'s Schema, options: ValidationOptions) -> Self {
        let draft = match schema.root_section() {
            Some(Section::Schema(r)) => schema.node(r).schema_draft(),
            _ => None,
        };
        let schema_budget = (schema.arena().obj_count() as u64).saturating_mul(STEPS_PER_NODE);
        Validator {
            schema,
            options,
            hooks: drafts::hooks_for(draft),
            slot_of: Arc::new(vec![u32::MAX; schema.arena().obj_count()]),
            slots: Arc::default(),
            temps: Vec::new(),
            root_selection: RootSelection::Original,
            root_url: None,
            uri: None,
            regexes: RegexCache::default(),
            steps: 0,
            step_budget: MAX_STEPS.max(schema_budget),
            limit_hit: false,
            recorded_changes: 0,
        }
    }

    /// The URL the schema was associated by: yls `finalizeResolvedSchema` sets it as `schema.url` of the root, and it
    /// becomes the `source` and `schemaUri` of problems of schemas without a `title`.
    #[must_use]
    pub fn with_root_url(mut self, url: &str) -> Self {
        self.root_url = Some(Arc::from(url));
        self
    }

    /// Selects a per-document schema without assigning the wrapper schema's URL to it.
    #[must_use]
    pub fn with_sequence_index(mut self, index: usize) -> Self {
        if let Some(item) = self.schema.sequence_item(index) {
            let section = self.schema.as_section(item);
            self.hooks = drafts::hooks_for(match section {
                Some(Section::Schema(r)) => self.schema.node(r).schema_draft(),
                _ => None,
            });
            self.root_selection = RootSelection::Sequence(section);
            self.root_url = None;
        }
        self
    }

    /// The document URI (`options.uri`), which `filePatternAssociation` is matched against.
    #[must_use]
    pub fn with_uri(mut self, uri: &str) -> Self {
        self.uri = Some(Arc::from(uri));
        self
    }

    /// yls `validateDocument(root, ...)`: the problems of one document, in yls's order.
    pub fn validate(&mut self, ast: &Ast) -> Vec<Problem> {
        let mut collector = Collector::NoOp;
        self.run_traversal(ast, &mut collector, false).problems
    }

    /// yls `BaseValidator.getMatchingSchemas(root, schema, options, focusOffset, exclude)`: schemas
    /// applicable to nodes of `ast`, in post-order.
    ///
    /// Pass `focus_offset = None` for yls's `-1`, and `call_from_auto_complete = true` for completion
    /// (`enum`, `const`, `if`, and `oneOf`/`anyOf` rules).
    pub fn matching_schemas(
        &mut self,
        ast: &Ast,
        focus_offset: Option<TextSize>,
        exclude: Option<AstId>,
        call_from_auto_complete: bool,
    ) -> Vec<SchemaMatch> {
        let mut collector = Collector::active(focus_offset, exclude);
        self.run_traversal(ast, &mut collector, call_from_auto_complete);
        collector.into_schemas()
    }

    fn run_traversal(
        &mut self,
        ast: &Ast,
        collector: &mut Collector,
        call_from_auto_complete: bool,
    ) -> Res {
        let section = match self.root_selection {
            RootSelection::Original => self.schema.root_section(),
            RootSelection::Sequence(section) => section,
        };
        let (Some(root), Some(Section::Schema(r))) = (ast.root(), section) else {
            return Res::new(self.options.is_kubernetes);
        };
        let doc_bytes = u64::from(u32::from(ast.node(root).length)).max(1);
        let doc_nodes = (ast.len() as u64).min(doc_bytes.saturating_mul(2));
        self.step_budget = self
            .step_budget
            .saturating_add(doc_nodes.saturating_mul(STEPS_PER_NODE));
        let hooks = self.hooks;
        let next_identity = u32::try_from(self.schema.arena().obj_count()).unwrap_or(u32::MAX / 2);
        let mut cx = Ctx {
            schema: self.schema,
            ast,
            st: self,
            hooks,
            call_from_auto_complete,
            next_identity,
            depth: 0,
            combinator_depth: 0,
            active: Vec::new(),
            memo: HashMap::new(),
            closest_titles: HashMap::new(),
        };
        let sch = cx.sch_of(r);
        if let Some(url) = cx.st.root_url.clone() {
            cx.set_url(sch, Some(url));
        }
        let mut res = Res::new(cx.st.options.is_kubernetes);
        cx.validate_node(root, sch, sch, &mut res, collector);
        collector.finalize_closest_titles(&cx.closest_titles);
        self.temps.clear();
        res
    }

    /// True when a limit ([`MAX_DEPTH`], [`MAX_STEPS`]) cut a validation short.
    #[must_use]
    pub fn limit_hit(&self) -> bool {
        self.limit_hit
    }

    /// Matches `text` against a JS `pattern` as a validator would (false for an invalid pattern).
    pub fn pattern_matches(&mut self, pattern: &str, text: &str) -> bool {
        self.regexes.get(pattern).is_some_and(|r| r.is_match(text))
    }
}

/// Validates one document with default state; see [`Validator`] to share state between documents.
#[must_use]
pub fn validate(schema: &Schema, ast: &Ast, options: ValidationOptions) -> Vec<Problem> {
    Validator::new(schema, options).validate(ast)
}

impl<'s, 'a> Ctx<'s, 'a> {
    pub fn n(&self, id: AstId) -> &'a AstNode {
        self.ast.node(id)
    }

    pub fn options(&self) -> ValidationOptions {
        self.st.options
    }

    pub fn kw(&self, s: Sch) -> Kw<'s> {
        Kw {
            schema: self.schema,
            content: s.content,
        }
    }

    pub fn js_string(&self, v: &Val) -> String {
        self.schema.arena().js_string(v)
    }

    fn new_slot(&mut self, slot: Slot) -> u32 {
        let id = u32::try_from(self.st.slots.len()).unwrap_or(u32::MAX >> 1);
        Arc::make_mut(&mut self.st.slots).push(slot);
        id
    }

    fn new_temp(&mut self, slot: Slot) -> u32 {
        let id = u32::try_from(self.st.temps.len()).unwrap_or(u32::MAX >> 1);
        self.st.temps.push(slot);
        id | TEMP
    }

    fn slot(&self, s: Sch) -> &Slot {
        if s.slot & TEMP == 0 {
            &self.st.slots[s.slot as usize]
        } else {
            &self.st.temps[(s.slot & !TEMP) as usize]
        }
    }

    fn slot_mut(&mut self, s: Sch) -> &mut Slot {
        if s.slot & TEMP == 0 {
            &mut Arc::make_mut(&mut self.st.slots)[s.slot as usize]
        } else {
            &mut self.st.temps[(s.slot & !TEMP) as usize]
        }
    }

    fn alloc_identity(&mut self) -> u32 {
        let id = self.next_identity;
        self.next_identity = self.next_identity.wrapping_add(1);
        id
    }

    /// The schema object of an arena node, with its persistent state.
    pub fn sch_of(&mut self, r: SchemaRef) -> Sch {
        let at = self.st.slot_of[r.index()];
        let slot = if at == u32::MAX {
            let node = self.schema.node(r);
            let url = node.get_str("url").map(Arc::from);
            let map = node.map();
            let compound = COMPOUND_KEYWORDS.iter().any(|k| map.contains_key(*k));
            let id = self.new_slot(Slot {
                url,
                compound,
                ..Slot::default()
            });
            Arc::make_mut(&mut self.st.slot_of)[r.index()] = id;
            id
        } else {
            at
        };
        Sch {
            content: Content::Ref(r),
            slot,
            identity: u32::try_from(r.index()).unwrap_or(0),
        }
    }

    fn temp(&mut self, content: Content) -> Sch {
        let slot = self.new_temp(Slot::default());
        let identity = self.alloc_identity();
        Sch {
            content,
            slot,
            identity,
        }
    }

    /// `asSchema(v)`: `None` for what yls leaves `null` (a `null` value); a string or number becomes `{ type: v }`.
    pub fn as_schema(&mut self, v: &Val) -> Option<Sch> {
        match v {
            Val::Obj(r) => Some(self.sch_of(*r)),
            Val::Bool(false) => Some(self.temp(Content::Never)),
            Val::Null => None,
            Val::Str(s) => match TYPE_NAMES.iter().position(|n| *n == &**s) {
                Some(i) => Some(self.temp(Content::Type(u8::try_from(i).unwrap_or(0)))),
                None => Some(self.bad_type(v)),
            },
            Val::Num(_) => Some(self.bad_type(v)),
            Val::Bool(true) | Val::Arr(_) => Some(self.temp(Content::Always)),
        }
    }

    /// `{ type: v }` for a string or number that is no type name; falsy `v` disables the type check.
    fn bad_type(&mut self, v: &Val) -> Sch {
        if !v.truthy() {
            return self.temp(Content::Always);
        }
        let text: Arc<str> = Arc::from(self.js_string(v));
        let slot = self.new_temp(Slot {
            bad_type: Some(text),
            ..Slot::default()
        });
        let identity = self.alloc_identity();
        Sch {
            content: Content::BadType,
            slot,
            identity,
        }
    }

    pub fn bad_type_text(&self, s: Sch) -> Option<Arc<str>> {
        self.slot(s).bad_type.clone()
    }

    /// What `validateNode` accepts as a schema argument without `asSchema`: objects (and arrays) only.
    pub fn raw_schema(&mut self, v: &Val) -> Option<Sch> {
        match v {
            Val::Obj(r) => Some(self.sch_of(*r)),
            Val::Arr(_) => Some(self.temp(Content::Always)),
            _ => None,
        }
    }

    /// `{ ...asSchema(v) }`: a shallow copy with its own `url`/`closestTitle`.
    pub fn copy_schema(&mut self, v: &Val) -> Sch {
        let source = self.as_schema(v);
        let (content, state) = match source {
            Some(s) => (s.content, self.slot(s).clone()),
            None => (Content::Always, Slot::default()),
        };
        let slot = self.new_temp(state);
        let identity = self.alloc_identity();
        Sch {
            content,
            slot,
            identity,
        }
    }

    /// Releases the slots made after `mark` (copies and temporaries that cannot be reached any more).
    pub fn slot_mark(&self) -> usize {
        self.st.temps.len()
    }

    pub fn slot_release(&mut self, mark: usize) {
        self.st.temps.truncate(mark);
    }

    pub fn url_of(&self, s: Sch) -> Option<Arc<str>> {
        self.slot(s).url.clone()
    }

    pub fn set_url(&mut self, s: Sch, url: Option<Arc<str>>) {
        if self.slot(s).url != url {
            self.slot_mut(s).url = url;
        }
    }

    pub fn closest_title(&self, s: Sch) -> Option<Arc<str>> {
        self.slot(s).closest_title.clone()
    }

    /// yls `getSchemaSource(schema, originalSchema)`.
    fn schema_source(&self, schema: Sch, original: Sch) -> String {
        let label: Option<String> = if let Some(t) = self.kw(schema).text("title") {
            Some(t)
        } else if let Some(t) = self.closest_title(schema) {
            Some(t.to_string())
        } else if let Some(t) = self.closest_title(original) {
            Some(t.to_string())
        } else {
            self.url_of(schema)
                .or_else(|| self.url_of(original))
                .filter(|u| !u.is_empty())
                .map(|u| uri::normalize(&u))
        };
        match label.filter(|l| !l.is_empty()) {
            Some(l) => format!("yaml-schema: {l}"),
            None => "YAML".to_owned(),
        }
    }

    /// yls `getSchemaUri`.
    fn schema_uri(&self, schema: Sch, original: Sch) -> Vec<String> {
        self.url_of(schema)
            .or_else(|| self.url_of(original))
            .filter(|u| !u.is_empty())
            .map_or_else(Vec::new, |u| vec![u.to_string()])
    }

    /// A warning with yls's source and `schemaUri` for `schema`.
    pub fn problem_at(
        &self,
        schema: Sch,
        original: Sch,
        offset: TextSize,
        length: TextSize,
        message: String,
    ) -> Problem {
        let end = TextSize::new(u32::from(offset).saturating_add(u32::from(length)));
        Problem {
            range: TextRange::new(offset, end),
            code: ERROR_CODE_UNDEFINED,
            severity: Severity::Warning,
            message,
            source: self.schema_source(schema, original),
            schema_uri: self.schema_uri(schema, original),
            data: ProblemData::None,
            kind: None,
            args: Vec::new(),
            custom_message: false,
        }
    }

    /// A warning on the whole node of `site`.
    pub fn problem_on_node(&self, site: Site, message: String) -> Problem {
        let n = self.n(site.node);
        self.problem_at(site.schema, site.original, n.offset, n.length, message)
    }

    /// Accounts `cost` units of work against the validator's step budget; returns `false` once exhausted.
    #[inline]
    pub fn charge(&mut self, cost: u64) -> bool {
        self.st.steps = self.st.steps.saturating_add(cost);
        if self.st.steps >= self.st.step_budget {
            self.st.limit_hit = true;
            return false;
        }
        true
    }

    #[inline]
    pub fn limit_exceeded(&self) -> bool {
        self.st.steps >= self.st.step_budget
    }

    pub fn enter_combinator(&mut self) {
        self.combinator_depth += 1;
    }

    pub fn leave_combinator(&mut self) {
        self.combinator_depth -= 1;
    }

    fn run_budgeted<T>(&mut self, f: impl FnOnce(&mut u64) -> T) -> T {
        let rem = self.st.step_budget.saturating_sub(self.st.steps);
        let mut budget = rem;
        let out = f(&mut budget);
        let spent = rem - budget;
        if spent > 0 {
            self.charge(spent);
        }
        out
    }

    /// Evaluates `getNodeValue` against the remaining step budget.
    pub fn node_value(&mut self, node: AstId, depth: usize) -> JVal {
        let ast = self.ast;
        self.run_budgeted(|budget| value::node_value(ast, node, depth, budget))
    }

    /// Evaluates `equals(one, other)` against the remaining step budget.
    pub fn value_equals(&mut self, one: &JVal, other: &Val) -> bool {
        let arena = self.schema.arena();
        self.run_budgeted(|budget| value::equals(one, other, arena, 0, budget))
    }

    /// yls `validateNode` into a freshly created `res` (eligible for combinator memoization).
    pub fn validate_node(
        &mut self,
        node: AstId,
        schema: Sch,
        original: Sch,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        self.validate_node_inner(node, schema, original, res, collector, true);
    }

    /// yls `validateNode` accumulating directly into an existing `res` (not memoized).
    pub fn validate_node_into(
        &mut self,
        node: AstId,
        schema: Sch,
        original: Sch,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        self.validate_node_inner(node, schema, original, res, collector, false);
    }

    fn validate_node_inner(
        &mut self,
        node: AstId,
        schema: Sch,
        original: Sch,
        res: &mut Res,
        collector: &mut Collector,
        fresh: bool,
    ) {
        if self.depth >= MAX_DEPTH || !self.charge(1) {
            self.st.limit_hit = true;
            return;
        }
        let draft_override = match self.kw(schema).get("_schemaDraft") {
            Some(Val::Num(n)) => n.as_u64().and_then(|d| u8::try_from(d).ok()),
            _ => None,
        };
        let effective_draft = draft_override.unwrap_or_else(|| self.hooks.draft().number());

        if self.url_of(schema).is_none_or(|u| u.is_empty()) {
            let url = self.url_of(original);
            self.set_url(schema, url);
        }
        let title = self
            .kw(schema)
            .text("title")
            .filter(|title| !title.is_empty())
            .map(Arc::<str>::from);
        let closest = title.or_else(|| self.closest_title(original));
        if self.slot(schema).closest_title != closest {
            self.slot_mut(schema).closest_title.clone_from(&closest);
        }
        if collector.is_active() {
            self.closest_titles.insert(schema.identity, closest);
        }

        let compound = self.slot(schema).compound;
        let active_key = if compound {
            match schema.content {
                Content::Ref(r) => Some((node, r, effective_draft)),
                _ => None,
            }
        } else {
            None
        };
        if let Some(ak) = active_key
            && self.active.contains(&ak)
        {
            self.st.limit_hit = true;
            return;
        }

        let collecting = collector.is_active();
        let memo_key = if fresh && compound && self.combinator_depth > 0 {
            if let Content::Ref(r) = schema.content {
                Some(MemoKey {
                    node,
                    schema: r,
                    draft: effective_draft,
                    url: self.url_of(schema).filter(|u| !u.is_empty()),
                    closest_title: self.closest_title(schema),
                    collecting,
                })
            } else {
                None
            }
        } else {
            None
        };
        if let Some(ref key) = memo_key
            && let Some(cached) = self.memo.get(key)
        {
            let match_len = cached.matches.as_ref().map_or(0, |(_, m)| m.len() as u64);
            let cost = MEMO_OP_COST
                .saturating_add((cached.res.work_cost() + match_len).saturating_mul(MEMO_OP_COST));
            if self.st.steps.saturating_add(cost) >= self.st.step_budget {
                self.st.steps = self.st.step_budget;
                self.st.limit_hit = true;
                return;
            }
            self.st.steps = self.st.steps.saturating_add(cost);
            res.clone_from(&cached.res);
            if let Some((root_id, matches)) = &cached.matches {
                collector.extend_with_root_identity(matches, *root_id, schema.identity);
            }
            return;
        }

        let match_start = collector.len();
        if let Some(ak) = active_key {
            self.active.push(ak);
        }
        self.depth += 1;
        match draft_override {
            Some(d) if d != self.hooks.draft().number() => {
                let previous = self.hooks;
                self.hooks = drafts::hooks_for(Some(d));
                self.validate_node_body(node, schema, original, res, collector);
                self.hooks = previous;
            }
            _ => self.validate_node_body(node, schema, original, res, collector),
        }
        self.depth -= 1;
        if active_key.is_some() {
            self.active.pop();
        }

        if let Some(key) = memo_key
            && !self.limit_exceeded()
        {
            let added = collector.slice_from(match_start);
            let total_cost = res.work_cost().saturating_add(added.len() as u64);
            if total_cost <= MAX_MEMO_COST {
                let cost = MEMO_OP_COST.saturating_add(total_cost.saturating_mul(MEMO_OP_COST));
                if self.charge(cost) {
                    if self.memo.len() >= MAX_MEMO_ENTRIES {
                        self.memo.clear();
                    }
                    let matches = collecting.then(|| (schema.identity, added.to_vec()));
                    self.memo.insert(
                        key,
                        MemoValue {
                            res: res.clone(),
                            matches,
                        },
                    );
                }
            }
        }
    }

    fn validate_node_body(
        &mut self,
        node: AstId,
        schema: Sch,
        original: Sch,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        let site = Site {
            node,
            schema,
            original,
        };
        let hooks = self.hooks;
        match &self.n(node).kind {
            AstKind::Object { .. } => self.validate_object_node(site, res, collector),
            AstKind::Array { .. } => hooks.validate_array_node(self, site, res, collector),
            AstKind::String(_) => self.validate_string_node(site, res),
            AstKind::Number { .. } => self.validate_number_node(site, res),
            AstKind::Property { value: Some(v), .. } => {
                self.validate_node(*v, schema, schema, res, collector);
            }
            _ => {}
        }
        if self.limit_exceeded() {
            return;
        }
        self.validate_generic_node(site, res, collector);
        if self.limit_exceeded() {
            return;
        }
        if collector.is_active() {
            let schema_ref = match schema.content {
                Content::Ref(r) => Some(r),
                _ => None,
            };
            collector.add(SchemaMatch {
                node,
                schema: schema_ref,
                inverted: false,
                closest_title: self.closest_title(schema),
                identity: schema.identity,
            });
        }
        hooks.apply_unevaluated_items(self, site, res, collector);
        if !self.limit_exceeded()
            && matches!(self.n(node).kind, AstKind::Object { .. })
            && hooks.collects_seen_keys()
        {
            let seen = self.collect_seen_keys(node);
            hooks.apply_unevaluated_properties(self, site, res, collector, &seen);
        }
    }

    pub fn doc_uri(&self) -> String {
        self.st.uri.as_deref().unwrap_or("undefined").to_owned()
    }

    pub fn new_result(&self) -> Res {
        Res::new(self.st.options.is_kubernetes)
    }

    pub fn regex_match(&mut self, pattern: &str, text: &str) -> Option<bool> {
        let (re, compiled) = self.st.regexes.get_with_compiled(pattern);
        let outcome = re.map(|r| r.is_match_checked(text));
        if compiled {
            self.charge(100 + pattern.len() as u64);
        }
        match outcome {
            Some(Ok(matched)) => {
                self.charge(1 + (text.len() / 64) as u64);
                Some(matched)
            }
            Some(Err(())) => {
                self.charge(REGEX_BACKTRACK_PENALTY);
                Some(true)
            }
            None => None,
        }
    }

    pub fn tracks_evaluated(&self) -> bool {
        self.hooks.tracks_evaluated()
    }
}

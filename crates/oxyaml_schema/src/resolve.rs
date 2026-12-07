//! Port of yls's `YAMLSchemaService.resolveSchemaContent` (yamlSchemaService.js, yls 2.0.0): `$ref`, `$id`, `$anchor`,
//! `$dynamicRef`, `$recursiveRef`, the `_merge` of a referenced node into the referencing one, the resource index and
//! the error texts. Names of the JS closures are kept in the doc comments so a diff against yls stays readable.
//!
//! Differences from yls, all deliberate:
//! - the JS awaits become plain calls: every external reference is resolved where it is found (yls starts them
//!   together and joins at the end);
//! - meta-validation of the schema against its dialect (AJV, `_metaValidateSchemaNode`) is a few hand-written checks
//!   (`meta.rs`), not AJV; the draft detection (`pickSchemaDraft`) is complete;
//! - a JS exception (`new URL` on a bad URL, `decodeURIComponent`, a missing `$anchor` fragment) aborts the
//!   resolution as it rejects yls's promise: [`ResolveError::Thrown`];
//! - bounded work: nesting of external documents ([`MAX_EXTERNAL_DEPTH`]) and total steps, because schemas are
//!   untrusted remote input.
#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::similar_names,
    clippy::ref_option,
    clippy::needless_pass_by_value,
    clippy::unused_self
)]

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use url::Url;

use crate::arena::{Arena, SchemaRef, Val};
use crate::id::{SchemaId, display_string, normalize_id, resolve_relative};
use crate::schema::Schema;
use crate::text::{Unresolved, load_schema};
use crate::{ResolveDiagnostic, ResolvedSchema, SCHEMA_RESOLVE_ERROR, SchemaLoader};

/// External documents nested deeper than this (A refs B refs C ...) are not followed.
pub const MAX_EXTERNAL_DEPTH: usize = 64;
const MAX_EXTERNAL_LOADS: usize = 64;
const RESOLUTION_TIMEOUT: Duration = Duration::from_secs(30);
/// Upper bound on walk steps and cloned nodes for one resolution (yls has none; a hostile schema graph must not spin forever).
/// The Kubernetes `all.json` bundle needs about 3.5M; at 2M every Kubernetes document lost its schema silently.
const WORK_LIMIT: u64 = 16_000_000;

/// Resolution stopped: yls would have thrown (its promise rejects and no schema comes back).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// The message of the JS exception.
    #[error("{0}")]
    Thrown(String),
    #[error("schema resolution exceeded its work limit")]
    WorkLimit,
}

type R<T> = Result<T, ResolveError>;

fn thrown<T>(m: &str) -> R<T> {
    Err(ResolveError::Thrown(m.to_owned()))
}

/// Keys that do not count as constraints next to a `$ref` (yls `REF_SIBLING_NONCONSTRAINT_KEYS`).
const NON_CONSTRAINT: &[&str] = &[
    "$ref",
    "_$ref",
    "$schema",
    "$id",
    "id",
    "_baseUri",
    "_sourceUri",
    "_schemaDraft",
    "$anchor",
    "$dynamicAnchor",
    "$dynamicRef",
    "$recursiveAnchor",
    "$recursiveRef",
    "definitions",
    "$defs",
    "$comment",
    "title",
    "description",
    "markdownDescription",
    "$vocabulary",
    "examples",
    "default",
    "url",
    "closestTitle",
    "unevaluatedProperties",
    "unevaluatedItems",
];

const DRAFT_4: u8 = 4;
const DRAFT_7: u8 = 7;
const DRAFT_2019: u8 = 19;
const DRAFT_2020: u8 = 20;

type Scope = BTreeMap<String, Vec<SchemaRef>>;
type Stack = Rc<BTreeSet<String>>;

#[derive(Clone, PartialEq, Eq, Hash)]
struct CloneKey {
    source: SchemaRef,
    base: String,
    rab: Option<String>,
    scope: Option<Rc<Scope>>,
    draft: Option<u8>,
    stack: Stack,
}

#[derive(Clone, Copy)]
struct CloneCtx<'c> {
    base: &'c str,
    rab: Option<&'c str>,
    scope: &'c Option<Rc<Scope>>,
    draft: Option<u8>,
    stack: &'c Stack,
}

impl CloneCtx<'_> {
    fn key(self, source: SchemaRef) -> CloneKey {
        CloneKey {
            source,
            base: self.base.to_owned(),
            rab: self.rab.map(str::to_owned),
            scope: self.scope.clone(),
            draft: self.draft,
            stack: self.stack.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum DepsKey {
    Root,
    Handle(String),
}

struct Item {
    node: SchemaRef,
    base: Arc<str>,
    source: Arc<str>,
    rab: Option<Arc<str>>,
    scope: Option<Rc<Scope>>,
    draft: Option<u8>,
    sib: Option<Rc<HashSet<String>>>,
}

/// An external reference found during a walk, not yet loaded.
struct Pending {
    node: SchemaRef,
    link_path: String,
    deps: DepsKey,
    stack: Stack,
    rab: Option<String>,
    scope: Option<Rc<Scope>>,
    targets: Vec<String>,
    embedded: Option<SchemaRef>,
}

struct Frag {
    node: SchemaRef,
    dynamic: bool,
}

#[derive(Default)]
struct ResEntry {
    root: Option<SchemaRef>,
    fragments: IndexMap<String, Frag>,
}

#[derive(Default)]
struct Handle {
    unresolved: Option<Unresolved>,
    deps: Vec<String>,
}

/// The state of one `resolveSchemaContent` call.
struct Resolver<'l> {
    loader: &'l dyn SchemaLoader,
    a: Arena,
    errors: Vec<ResolveDiagnostic>,
    handles: HashMap<String, Handle>,
    root_deps: Vec<String>,
    index: HashMap<String, ResEntry>,
    lookup_roots: HashMap<SchemaRef, SchemaRef>,
    draft_cache: HashMap<String, Option<u8>>,
    clone_cache: HashMap<CloneKey, SchemaRef>,
    schema: Val,
    /// The root schema's url: `loc` of `resolveSchemaContent`, in every meta-validation message.
    root_url: String,
    work: u64,
    depth: usize,
    deadline: Instant,
    external_loads: usize,
}

/// What `resolveRefs` was called for: the node's document.
#[derive(Clone, Copy)]
struct Env<'e> {
    parent: &'e Val,
    url: &'e str,
    deps: &'e DepsKey,
    stack: &'e Stack,
}

/// The per-node values `_handleRef` receives.
struct NodeState {
    base: Arc<str>,
    source: Arc<str>,
    draft: Option<u8>,
    rab: Option<Arc<str>>,
    scope: Option<Rc<Scope>>,
    sib: Option<Rc<HashSet<String>>>,
}

/// Loads `id` through `loader` and resolves it (yls `loadSchema` then `resolveSchemaContent`).
///
/// Never panics. Problems yls reports are in `errors`; an exception yls would throw is an `Err`.
///
/// # Errors
/// [`ResolveError`]: a JS exception of yls's resolution, or the work limit.
pub fn resolve_schema(
    loader: &dyn SchemaLoader,
    id: &SchemaId,
) -> Result<ResolvedSchema, ResolveError> {
    let mut r = Resolver::new(loader);
    let url = id.as_str().to_owned();
    let un = load_schema(&mut r.a, loader, &url, r.deadline);
    r.resolve_content(un, &url)
}

impl<'l> Resolver<'l> {
    fn new(loader: &'l dyn SchemaLoader) -> Self {
        Resolver {
            loader,
            a: Arena::default(),
            errors: Vec::new(),
            handles: HashMap::new(),
            root_deps: Vec::new(),
            index: HashMap::new(),
            lookup_roots: HashMap::new(),
            draft_cache: HashMap::new(),
            clone_cache: HashMap::new(),
            schema: Val::Null,
            root_url: String::new(),
            work: 0,
            depth: 0,
            deadline: Instant::now() + RESOLUTION_TIMEOUT,
            external_loads: 0,
        }
    }

    fn tick(&mut self) -> R<()> {
        self.work += 1;
        if self.work > WORK_LIMIT {
            return Err(ResolveError::WorkLimit);
        }
        Ok(())
    }

    fn diag(&mut self, message: String, code: u32, related: &str) {
        self.errors.push(ResolveDiagnostic {
            message,
            code,
            related_uri: Some(related.to_owned()),
        });
    }

    fn reference_load_error(&mut self, target: &str, link_path: &str, reason: &str, code: u32) {
        let loc = if link_path.is_empty() {
            target.to_owned()
        } else {
            format!("{target}#{link_path}")
        };
        self.diag(
            format!("Problems loading reference '{loc}': {reason}"),
            code,
            target,
        );
    }

    fn load_external(&mut self, target: &str, link_path: &str) -> R<Option<Unresolved>> {
        self.tick()?;
        let reason = if Instant::now() >= self.deadline {
            "Schema resolution deadline exceeded."
        } else if self.external_loads >= MAX_EXTERNAL_LOADS {
            "Schema resolution external load limit exceeded."
        } else {
            self.external_loads += 1;
            let un = load_schema(&mut self.a, self.loader, target, self.deadline);
            if Instant::now() < self.deadline {
                return Ok(Some(un));
            }
            "Schema resolution deadline exceeded."
        };
        self.reference_load_error(target, link_path, reason, SCHEMA_RESOLVE_ERROR);
        Ok(None)
    }

    // ---- resolveSchemaContent ------------------------------------------------------------------------------------

    fn resolve_content(mut self, un: Unresolved, url: &str) -> R<ResolvedSchema> {
        self.errors.clone_from(&un.errors);
        url.clone_into(&mut self.root_url);
        let raw = un.schema;
        if !matches!(raw, Val::Obj(_) | Val::Bool(_)) {
            let got = match raw {
                Val::Null => "null",
                Val::Arr(_) => "array",
                Val::Num(_) => "number",
                _ => "string",
            };
            let msg = format!(
                "Schema '{}' is not valid: expected a JSON Schema object or boolean, got \"{got}\".",
                display_string(url)
            );
            self.diag(msg, SCHEMA_RESOLVE_ERROR, url);
            let empty = Val::Obj(self.a.new_obj());
            self.schema = empty;
            return Ok(self.finish());
        }
        self.schema = raw;
        let schema = self.schema.clone();
        self.index_schema_resources(&schema, url)?;
        let mut stack = BTreeSet::new();
        let root_resource = match &self.schema {
            Val::Obj(o) => self
                .a
                .get_str(*o, "_baseUri")
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string()),
            _ => None,
        }
        .unwrap_or_else(|| url.to_owned());
        if !root_resource.is_empty() {
            stack.insert(root_resource);
        }
        let stack: Stack = Rc::new(stack);
        let parent = self.schema.clone();
        let env = Env {
            parent: &parent,
            url,
            deps: &DepsKey::Root,
            stack: &stack,
        };
        self.resolve_refs(&parent, env, None, None)?;
        Ok(self.finish())
    }

    fn finish(self) -> ResolvedSchema {
        // Walk transitive `$ref` handles so `dependencies` matches yls's `onResourceChange` chain.
        let mut dependencies = Vec::new();
        let mut seen = HashSet::new();
        let mut queue: VecDeque<String> = self.root_deps.into_iter().collect();
        while let Some(dep) = queue.pop_front() {
            if seen.insert(dep.clone()) {
                if let Some(handle) = self.handles.get(&dep) {
                    for nested in &handle.deps {
                        if !seen.contains(nested) {
                            queue.push_back(nested.clone());
                        }
                    }
                }
                dependencies.push(SchemaId::new(&dep));
            }
        }
        ResolvedSchema {
            schema: Arc::new(Schema::new(self.a, self.schema)),
            errors: self.errors,
            dependencies,
        }
    }

    fn add_dep(&mut self, key: &DepsKey, uri: &str) {
        let list = match key {
            DepsKey::Root => &mut self.root_deps,
            DepsKey::Handle(h) => &mut self.handles.entry(h.clone()).or_default().deps,
        };
        if !list.iter().any(|d| d == uri) {
            list.push(uri.to_owned());
        }
    }

    /// `_resolveAgainstBase` with the workspace context's `new URL(ref, base).toString()`.
    fn resolve_against_base(&self, base: &str, reference: &str) -> R<String> {
        resolve_relative(base, reference).or_else(|m| thrown(&m))
    }

    fn preserve_lookup_root(&mut self, root: &Val) {
        if let Val::Obj(o) = root
            && !self.lookup_roots.contains_key(o)
        {
            let copy = self.a.obj(*o).clone();
            let snapshot = self.a.new_obj_from(copy);
            self.lookup_roots.insert(*o, snapshot);
        }
    }

    fn res_entry(&mut self, uri: &str) -> &mut ResEntry {
        self.index.entry(uri.to_owned()).or_default()
    }

    fn register_resource_root(&mut self, uri: &str, root: SchemaRef) {
        let entry = self.res_entry(uri);
        if entry.root.is_some() {
            return;
        }
        entry.root = Some(root);
        self.preserve_lookup_root(&Val::Obj(root));
    }

    /// `collectSchemaNodes`: the objects among the values, arrays flattened.
    fn collect_nodes<'a>(
        &'a self,
        values: impl IntoIterator<Item = &'a Val>,
        mut push: impl FnMut(SchemaRef),
    ) {
        let mut seen_arrays = HashSet::new();
        let mut stack = Vec::new();
        for mut value in values {
            loop {
                match value {
                    Val::Obj(o) => push(*o),
                    Val::Arr(r) if seen_arrays.insert(*r) => {
                        stack.extend(self.a.arr(*r).iter().rev());
                    }
                    _ => {}
                }
                let Some(entry) = stack.pop() else { break };
                value = entry;
            }
        }
    }

    /// The child schemas yls walks, in its argument order. `with_defs` adds `definitions` and `$defs` (indexing does).
    fn child_nodes(&self, node: SchemaRef, with_defs: bool, push: impl FnMut(SchemaRef)) {
        let mut single = [None; 10];
        let mut maps = [None; 6];
        let mut lists = [None; 4];
        for (key, value) in self.a.obj(node) {
            let slot = match key.as_ref() {
                "not" => &mut single[0],
                "if" => &mut single[1],
                "then" => &mut single[2],
                "else" => &mut single[3],
                "contains" => &mut single[4],
                "propertyNames" => &mut single[5],
                "additionalProperties" => &mut single[6],
                "items" => &mut single[7],
                "additionalItems" => &mut single[8],
                "prefixItems" => &mut single[9],
                "properties" => &mut maps[0],
                "patternProperties" => &mut maps[1],
                "definitions" if with_defs => &mut maps[2],
                "$defs" if with_defs => &mut maps[3],
                "dependentSchemas" => &mut maps[4],
                "dependencies" => &mut maps[5],
                "allOf" => &mut lists[0],
                "anyOf" => &mut lists[1],
                "oneOf" => &mut lists[2],
                "schemaSequence" => &mut lists[3],
                _ => continue,
            };
            *slot = Some(value);
        }
        let values = single
            .into_iter()
            .flatten()
            .chain(maps.into_iter().flatten().flat_map(|v| self.a.values_of(v)))
            .chain(lists.into_iter().flatten());
        self.collect_nodes(values, push);
    }

    // ---- draft detection (pickSchemaDraft) -----------------------------------------------------------------------

    fn pick_schema_draft(&mut self, v: Option<&Val>) -> R<Option<u8>> {
        let Some(v) = v.filter(|v| v.truthy()) else {
            return Ok(None);
        };
        let raw = match v {
            Val::Str(s) => s.to_string(),
            Val::Obj(o) => self
                .a
                .get_truthy(*o, "$id")
                .or_else(|| self.a.get_truthy(*o, "id"))
                .and_then(|x| x.as_str().map(str::to_owned))
                .unwrap_or_default(),
            _ => String::new(),
        };
        let s = normalize_schema_draft_uri(&raw);
        if let Some(d) = known_draft(&s) {
            return Ok(Some(d));
        }
        if let Some(c) = self.draft_cache.get(&s) {
            return Ok(*c);
        }
        // a custom dialect: load its meta-schema and infer the base dialect from its own $schema
        let result = match self.load_external(&s, "")? {
            Some(Unresolved {
                schema: Val::Obj(o),
                errors,
            }) if errors.is_empty() => self.a.get_str(o, "$schema").and_then(|d| known_draft(&d)),
            _ => None,
        };
        self.draft_cache.insert(s, result);
        Ok(result)
    }

    // ---- _indexSchemaResources -----------------------------------------------------------------------------------

    fn index_schema_resources(&mut self, root: &Val, initial_base: &str) -> R<()> {
        let Val::Obj(root_id) = root else {
            return Ok(());
        };
        let root_id = *root_id;
        let source = Arc::<str>::from(initial_base);
        let source_key = Arc::<str>::from("_sourceUri");
        let mut pre = vec![(root_id, source.clone())];
        let mut seen: HashSet<SchemaRef> = HashSet::new();
        let mut order: Vec<SchemaRef> = Vec::new();
        while let Some((node, mut base)) = pre.pop() {
            self.tick()?;
            if !seen.insert(node) {
                continue;
            }
            order.push(node);
            if !source.is_empty() {
                self.a
                    .obj_mut(node)
                    .insert(source_key.clone(), Val::Str(source.clone()));
            }
            let id = self
                .a
                .get_truthy(node, "$id")
                .or_else(|| self.a.get_truthy(node, "id"));
            if let Some(id) = id {
                let id = self.a.js_string(&id);
                let resolved = Arc::<str>::from(self.resolve_against_base(&base, &id)?);
                self.a.set(node, "_baseUri", Val::Str(resolved.clone()));
                match resolved.find('#') {
                    Some(h) if h < resolved.len() - 1 => {
                        let frag = resolved[h + 1..].to_owned();
                        self.res_entry(&base).fragments.insert(
                            frag,
                            Frag {
                                node,
                                dynamic: false,
                            },
                        );
                    }
                    _ => {
                        base = resolved;
                        self.register_resource_root(&base, node);
                    }
                }
            }
            if node == root_id {
                self.register_resource_root(initial_base, node);
            }
            if let Some(Val::Str(anchor)) = self.a.get_truthy(node, "$anchor") {
                self.res_entry(&base).fragments.insert(
                    anchor.to_string(),
                    Frag {
                        node,
                        dynamic: false,
                    },
                );
            }
            if let Some(Val::Str(anchor)) = self.a.get_truthy(node, "$dynamicAnchor") {
                self.a.set(node, "_baseUri", Val::Str(base.clone()));
                self.res_entry(&base).fragments.insert(
                    anchor.to_string(),
                    Frag {
                        node,
                        dynamic: true,
                    },
                );
            }
            self.child_nodes(node, true, |child| pre.push((child, base.clone())));
        }
        // _metaValidateSchemaNode: the draft is recorded, then the meta-schema check (see `meta`)
        for node in order.into_iter().rev() {
            if node == root_id || self.a.get_truthy(node, "$schema").is_some() {
                let dollar = self.a.get(node, "$schema").cloned();
                if let Some(d) = self.pick_schema_draft(dollar.as_ref())? {
                    self.a.set(node, "_schemaDraft", Val::Num(d.into()));
                    let lines = crate::meta::errors(&self.a, node, d);
                    if !lines.is_empty() {
                        let msg = format!(
                            "Schema '{}' is not valid: \n{}",
                            display_string(&self.root_url),
                            lines.join("\n")
                        );
                        let related = self.root_url.clone();
                        self.diag(msg, SCHEMA_RESOLVE_ERROR, &related);
                    }
                }
            }
        }
        Ok(())
    }

    // ---- _findSection, _merge ------------------------------------------------------------------------------------

    fn find_section(&self, root: &Val, ref_path: &str, source_uri: &str) -> R<Option<Val>> {
        if ref_path.is_empty() {
            return Ok(Some(root.clone()));
        }
        if let Some(pointer) = ref_path.strip_prefix('/') {
            let snapshot = match root {
                Val::Obj(o) => self.lookup_roots.get(o).copied().map(Val::Obj),
                _ => None,
            };
            let mut cur = snapshot.as_ref().unwrap_or(root);
            for part in pointer.split('/') {
                let key = if part.contains('~') {
                    Cow::Owned(part.replace("~1", "/").replace("~0", "~"))
                } else {
                    Cow::Borrowed(part)
                };
                let value = match cur {
                    Val::Obj(o) => self.a.get(*o, &key),
                    Val::Arr(r) => canonical_index(&key).and_then(|i| self.a.arr(*r).get(i)),
                    _ => None,
                };
                let Some(value) = value.filter(|v| !matches!(v, Val::Null)) else {
                    return Ok(None);
                };
                cur = value;
            }
            return Ok(Some(cur.clone()));
        }
        match self
            .index
            .get(source_uri)
            .and_then(|e| e.fragments.get(ref_path))
        {
            Some(f) => Ok(Some(Val::Obj(f.node))),
            None => thrown("Cannot read properties of undefined (reading 'node')"),
        }
    }

    fn merge(
        &mut self,
        target: SchemaRef,
        source_root: &Val,
        source_uri: &str,
        ref_path: &str,
        clone: Option<CloneCtx<'_>>,
    ) -> R<()> {
        let section = self.find_section(source_root, ref_path, source_uri)?;
        match section {
            Some(Val::Bool(b)) => {
                if !b {
                    let empty = self.a.new_obj();
                    self.a.set(target, "not", Val::Obj(empty));
                }
            }
            Some(Val::Obj(sid)) => {
                let source = if let Some(ctx) = clone {
                    let key = ctx.key(sid);
                    if let Some(&cached) = self.clone_cache.get(&key) {
                        cached
                    } else {
                        match self
                            .a
                            .clone_deep(&Val::Obj(sid), &mut self.work, WORK_LIMIT)
                        {
                            Some(Val::Obj(c)) => {
                                self.clone_cache.insert(key, c);
                                c
                            }
                            Some(_) => sid,
                            None => return Err(ResolveError::WorkLimit),
                        }
                    }
                } else {
                    sid
                };
                self.a.copy_missing(target, source, None);
                if let Some((key, value)) = self
                    .a
                    .obj(source)
                    .get_key_value("_sourceUri")
                    .filter(|(_, value)| value.truthy())
                {
                    let (key, value) = (key.clone(), value.clone());
                    self.a.obj_mut(target).insert(key, value);
                }
            }
            Some(Val::Arr(r)) => {
                let items = self.a.arr(r).to_vec();
                for (i, v) in items.into_iter().enumerate() {
                    let key = i.to_string();
                    if !self.a.obj(target).contains_key(key.as_str()) {
                        self.a.set(target, &key, v);
                    }
                }
            }
            _ => {
                let msg = format!("$ref '{ref_path}' in '{source_uri}' cannot be resolved.");
                self.diag(msg, SCHEMA_RESOLVE_ERROR, source_uri);
            }
        }
        Ok(())
    }

    // ---- resolveExternalLink -------------------------------------------------------------------------------------

    /// `_resolveRefUri`.
    fn resolve_ref_uri(&self, parent_url: &str, ref_uri: &str) -> R<String> {
        let against = self.resolve_against_base(parent_url, ref_uri)?;
        if !ref_uri.starts_with('/') {
            return Ok(against);
        }
        let parent_res = self.index.get(parent_url).and_then(|e| e.root);
        let Some(pid) = parent_res.and_then(|r| {
            self.a
                .get_truthy(r, "$id")
                .or_else(|| self.a.get_truthy(r, "id"))
        }) else {
            return Ok(against);
        };
        let resolved_parent = self.resolve_against_base(parent_url, &self.a.js_string(&pid))?;
        if !resolved_parent.starts_with("http://") && !resolved_parent.starts_with("https://") {
            return Ok(against);
        }
        self.resolve_against_base(&resolved_parent, ref_uri)
    }

    /// The synchronous start of `resolveExternalLink`: yls begins every external reference of a walk before any of
    /// them has loaded, so what is already indexed is decided here.
    fn launch(
        &mut self,
        node: SchemaRef,
        uri: &str,
        link_path: &str,
        parent_url: &str,
        parent_source: &str,
        deps: &DepsKey,
        stack: &Stack,
        rab: Option<&str>,
        scope: &Option<Rc<Scope>>,
    ) -> R<Pending> {
        let resolved = self.resolve_ref_uri(parent_url, uri)?;
        let embedded = self.index.get(&resolved).and_then(|e| e.root);
        let local = if embedded.is_some() {
            None
        } else {
            resolve_local_sibling(parent_source, &resolved)
        };
        let targets = match local {
            Some(l) if l != resolved => vec![l, resolved],
            _ => vec![resolved],
        };
        Ok(Pending {
            node,
            link_path: link_path.to_owned(),
            deps: deps.clone(),
            stack: stack.clone(),
            rab: rab.map(str::to_owned),
            scope: scope.clone(),
            targets,
            embedded,
        })
    }

    /// The continuation of the external links of one walk (`Promise.all(openPromises)`): yls interleaves them at its
    /// awaits, so all of them load and report load errors first and merge afterwards.
    fn run_pending(&mut self, list: Vec<Pending>) -> R<()> {
        let mut ready: Vec<(Pending, Val, String, DepsKey)> = Vec::new();
        for p in list {
            let mut idx = 0;
            loop {
                let target = p.targets[idx].clone();
                let embedded = if idx == 0 {
                    p.embedded
                } else {
                    self.index.get(&target).and_then(|e| e.root)
                };
                if let Some(e) = embedded {
                    let deps = p.deps.clone();
                    ready.push((p, Val::Obj(e), target, deps));
                    break;
                }
                if self.depth >= MAX_EXTERNAL_DEPTH {
                    let msg = format!(
                        "Problems loading reference '{target}': nested more than {MAX_EXTERNAL_DEPTH} schema documents deep."
                    );
                    self.diag(msg, SCHEMA_RESOLVE_ERROR, &target);
                    break;
                }
                if self
                    .handles
                    .get(&target)
                    .is_none_or(|h| h.unresolved.is_none())
                {
                    let Some(un) = self.load_external(&target, &p.link_path)? else {
                        break;
                    };
                    self.handles.entry(target.clone()).or_default().unresolved = Some(un);
                }
                let un = self.handles[&target]
                    .unresolved
                    .clone()
                    .unwrap_or_else(|| Unresolved {
                        schema: Val::Null,
                        errors: Vec::new(),
                    });
                if un.errors.iter().any(|e| {
                    e.message
                        .to_lowercase()
                        .contains("unable to load schema from")
                }) && idx + 1 < p.targets.len()
                {
                    idx += 1;
                    continue;
                }
                if let Some(first) = un.errors.first() {
                    self.reference_load_error(&target, &p.link_path, &first.message, first.code);
                }
                self.index_schema_resources(&un.schema, &target)?;
                let handle_deps = DepsKey::Handle(target.clone());
                ready.push((p, un.schema, target, handle_deps));
                break;
            }
        }
        for (p, root, target, resolve_deps) in ready {
            self.attach(
                p.node,
                &root,
                &target,
                &p.link_path,
                &p.deps,
                &resolve_deps,
                &p.stack,
                p.rab.as_deref(),
                &p.scope,
            )?;
        }
        Ok(())
    }

    /// `resolveExternalLink`: an embedded resource is attached synchronously (the `async` body runs up to its first
    /// `await`), any other target after the walk.
    fn spawn(&mut self, p: Pending, pending: &mut Vec<Pending>) -> R<()> {
        if p.embedded.is_some() {
            return self.run_pending(vec![p]);
        }
        pending.push(p);
        Ok(())
    }

    /// `_attachResolvedSchema`.
    fn attach(
        &mut self,
        node: SchemaRef,
        schema_root: &Val,
        schema_uri: &str,
        link_path: &str,
        parent_deps: &DepsKey,
        resolve_deps: &DepsKey,
        stack: &Stack,
        rab: Option<&str>,
        scope: &Option<Rc<Scope>>,
    ) -> R<()> {
        self.add_dep(parent_deps, schema_uri);
        let mut next = (**stack).clone();
        next.insert(schema_uri.to_owned());
        let next: Stack = Rc::new(next);
        let clone = (scope.is_some() || rab.is_some()).then_some(CloneCtx {
            base: schema_uri,
            rab,
            scope,
            draft: None,
            stack: &next,
        });
        self.merge(node, schema_root, schema_uri, link_path, clone)?;
        if rab.is_none() || self.a.get_truthy(node, "_baseUri").is_none() {
            self.a.set(node, "_baseUri", Val::str(schema_uri));
        }
        self.a.set(node, "url", Val::str(schema_uri));
        let env = Env {
            parent: schema_root,
            url: schema_uri,
            deps: resolve_deps,
            stack: &next,
        };
        self.depth += 1;
        let r = self.resolve_refs(&Val::Obj(node), env, rab.map(Arc::from), scope.clone());
        self.depth -= 1;
        r
    }

    // ---- resolveRefs ---------------------------------------------------------------------------------------------

    fn resolve_refs(
        &mut self,
        node: &Val,
        env: Env<'_>,
        rab: Option<Arc<str>>,
        scope: Option<Rc<Scope>>,
    ) -> R<()> {
        let Val::Obj(node_id) = node else {
            return Ok(());
        };
        let base = Arc::<str>::from(env.url);
        let source = self
            .a
            .get_str(*node_id, "_sourceUri")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| base.clone());
        let mut walk = vec![Item {
            node: *node_id,
            base,
            source,
            rab: rab.clone(),
            scope: scope.clone(),
            draft: None,
            sib: None,
        }];
        let mut seen: HashSet<SchemaRef> = HashSet::new();
        let mut pending: Vec<Pending> = Vec::new();
        self.preserve_lookup_root(env.parent);
        // handle file path with fragments
        if let Some(h) = env.url.find('#')
            && h > 0
        {
            let (seg0, seg1) = split2(env.url);
            if !seg0.is_empty() && !seg1.is_empty() {
                let new_schema = self.a.new_obj();
                let src = match &self.schema {
                    Val::Obj(o) => self
                        .a
                        .get_truthy(*o, "_sourceUri")
                        .and_then(|v| v.as_str().map(str::to_owned)),
                    _ => None,
                }
                .unwrap_or_else(|| env.url.to_owned());
                let p = self.launch(
                    new_schema,
                    seg0,
                    seg1,
                    env.url,
                    &src,
                    env.deps,
                    env.stack,
                    rab.as_deref(),
                    &scope,
                )?;
                self.run_pending(vec![p])?;
                if let Val::Obj(old) = self.schema {
                    self.a.copy_missing(new_schema, old, Some("required"));
                }
                self.schema = Val::Obj(new_schema);
            }
        }
        while let Some(item) = walk.pop() {
            self.tick()?;
            let next = item.node;
            if !seen.insert(next) {
                continue;
            }
            let base = self
                .a
                .get_str(next, "_baseUri")
                .filter(|s| !s.is_empty())
                .unwrap_or(item.base);
            let source = self
                .a
                .get_str(next, "_sourceUri")
                .filter(|s| !s.is_empty())
                .or_else(|| Some(item.source).filter(|s| !s.is_empty()))
                .unwrap_or_else(|| base.clone());
            let draft = match self.a.get(next, "_schemaDraft") {
                Some(Val::Num(n)) => n.as_u64().and_then(|d| u8::try_from(d).ok()),
                _ => None,
            }
            .or(item.draft);
            let node_rab = item.rab.or_else(|| {
                self.a
                    .get_truthy(next, "$recursiveAnchor")
                    .map(|_| base.clone())
            });
            let st = NodeState {
                base,
                source,
                draft,
                rab: node_rab,
                scope: item.scope,
                sib: item.sib,
            };
            self.handle_ref(next, st, env, &mut walk, &mut pending)?;
        }
        self.run_pending(pending)
    }

    fn has_ref_siblings(&self, node: SchemaRef) -> bool {
        self.a
            .obj(node)
            .keys()
            .any(|k| !NON_CONSTRAINT.contains(&&**k))
    }

    fn delete_non_constraint(&mut self, node: SchemaRef) {
        let doomed: Vec<_> = self
            .a
            .obj(node)
            .keys()
            .filter(|k| !NON_CONSTRAINT.contains(&&***k))
            .cloned()
            .collect();
        for k in doomed {
            self.a.obj_mut(node).shift_remove(&k);
        }
    }

    /// `_addResourceDynamicAnchors`.
    fn add_resource_dynamic_anchors(
        &self,
        scope: &Option<Rc<Scope>>,
        resource: &str,
    ) -> Option<Rc<Scope>> {
        let Some(entry) = self.index.get(resource) else {
            return scope.clone();
        };
        if entry.fragments.is_empty() {
            return scope.clone();
        }
        let mut result: Option<Scope> = None;
        for (name, frag) in &entry.fragments {
            if !frag.dynamic {
                continue;
            }
            let current: Vec<SchemaRef> = result
                .as_ref()
                .or(scope.as_deref())
                .and_then(|m| m.get(name))
                .cloned()
                .unwrap_or_default();
            if current.iter().any(|n| {
                self.a
                    .get_str(*n, "_baseUri")
                    .is_some_and(|b| &*b == resource)
            }) {
                continue;
            }
            let r = result.get_or_insert_with(|| scope.as_deref().cloned().unwrap_or_default());
            let mut c = current;
            c.push(frag.node);
            r.insert(name.clone(), c);
        }
        match result {
            Some(r) => Some(Rc::new(r)),
            None => scope.clone(),
        }
    }

    /// `_mergeIfResourceAlreadyInResolutionStack`.
    fn merge_if_in_stack(
        &mut self,
        next: SchemaRef,
        st: &NodeState,
        current_scope: &Option<Rc<Scope>>,
        env: Env<'_>,
        seen_refs: &mut HashSet<String>,
        reference: &str,
        resolved_resource: &str,
        frag: &str,
    ) -> R<bool> {
        if !env.stack.contains(resolved_resource) {
            return Ok(false);
        }
        let Some(source) = self.index.get(resolved_resource).and_then(|e| e.root) else {
            return Ok(false);
        };
        if !seen_refs.contains(reference) {
            let clone = st.rab.as_deref().map(|rab| CloneCtx {
                base: &st.base,
                rab: Some(rab),
                scope: current_scope,
                draft: st.draft,
                stack: env.stack,
            });
            self.merge(next, &Val::Obj(source), resolved_resource, frag, clone)?;
            seen_refs.insert(reference.to_owned());
        }
        Ok(true)
    }

    /// `_handleRef`.
    fn handle_ref(
        &mut self,
        next: SchemaRef,
        st: NodeState,
        env: Env<'_>,
        walk: &mut Vec<Item>,
        pending: &mut Vec<Pending>,
    ) -> R<()> {
        let current_scope = self.add_resource_dynamic_anchors(&st.scope, &st.base);
        let defs = self
            .a
            .get(next, "definitions")
            .filter(|v| v.truthy())
            .or_else(|| self.a.get(next, "$defs"));
        if let Some(defs) = defs {
            self.collect_nodes(self.a.values_of(defs), |n| {
                walk.push(Item {
                    node: n,
                    base: st.base.clone(),
                    source: st.source.clone(),
                    rab: st.rab.clone(),
                    scope: current_scope.clone(),
                    draft: None,
                    sib: None,
                });
            });
        }
        let mut seen_refs: HashSet<String> = HashSet::new();
        loop {
            self.tick()?;
            let dyn_ref = self.a.get(next, "$dynamicRef").cloned();
            let rec_ref = self.a.get(next, "$recursiveRef").cloned();
            let plain_ref = self.a.get(next, "$ref").cloned();
            if ![&dyn_ref, &rec_ref, &plain_ref]
                .iter()
                .any(|v| v.as_ref().is_some_and(Val::truthy))
            {
                break;
            }
            let is_dynamic = matches!(dyn_ref, Some(Val::Str(_)));
            let is_recursive = !is_dynamic && matches!(rec_ref, Some(Val::Str(_)));
            let raw = [dyn_ref, rec_ref, plain_ref]
                .into_iter()
                .flatten()
                .find(|v| *v != Val::Null);
            let Some(Val::Str(raw)) = raw else { break };
            self.a.set(next, "_$ref", Val::Str(raw.clone()));
            let reference = if raw.contains('%') {
                Cow::Owned(
                    oxyaml_syntax::decode_uri_component(&raw)
                        .or_else(|()| thrown("URI malformed"))?,
                )
            } else {
                Cow::Borrowed(raw.as_ref())
            };
            let (base_uri, frag) = split2(&reference);
            let resource = if base_uri.is_empty() {
                Cow::Borrowed(st.base.as_ref())
            } else {
                Cow::Owned(self.resolve_against_base(&st.base, base_uri)?)
            };
            if self.has_ref_siblings(next) {
                if matches!(st.draft, Some(DRAFT_4 | DRAFT_7)) {
                    self.delete_non_constraint(next);
                } else {
                    let resolved_key = format!("{resource}#{frag}");
                    if st.sib.as_ref().is_some_and(|s| s.contains(&resolved_key)) {
                        break;
                    }
                    self.rewrite_ref_with_siblings_to_all_of(next);
                    if let Some(Val::Arr(all_of)) = self.a.get(next, "allOf").cloned() {
                        for (i, entry) in self.a.arr(all_of).to_vec().into_iter().enumerate() {
                            if let Val::Obj(e) = entry {
                                let sib = (i == 0).then(|| {
                                    let mut s: HashSet<String> =
                                        st.sib.as_deref().cloned().unwrap_or_default();
                                    s.insert(resolved_key.clone());
                                    Rc::new(s)
                                });
                                walk.push(Item {
                                    node: e,
                                    base: st.base.clone(),
                                    source: st.source.clone(),
                                    rab: st.rab.clone(),
                                    scope: current_scope.clone(),
                                    draft: None,
                                    sib,
                                });
                            }
                        }
                    }
                    return Ok(());
                }
            }
            for k in ["$dynamicRef", "$recursiveRef", "$ref"] {
                self.a.obj_mut(next).shift_remove(k);
            }
            if is_recursive && (reference == "#" || reference.is_empty()) {
                // Draft-2019+: $recursiveRef
                let target_root = self.index.get(st.base.as_ref()).and_then(|e| e.root);
                let root_has_anchor =
                    target_root.is_some_and(|r| self.a.get_truthy(r, "$recursiveAnchor").is_some());
                let recursive_base = match (&st.rab, root_has_anchor) {
                    (Some(b), true) => b.as_ref(),
                    _ => st.base.as_ref(),
                };
                if !recursive_base.is_empty() {
                    if env.stack.contains(recursive_base) || recursive_base == st.base.as_ref() {
                        let source_root = self
                            .index
                            .get(recursive_base)
                            .and_then(|e| e.root)
                            .map_or_else(|| env.parent.clone(), Val::Obj);
                        if !seen_refs.contains(reference.as_ref()) {
                            self.merge(next, &source_root, recursive_base, "", None)?;
                            seen_refs.insert(reference.into_owned());
                        }
                        continue;
                    }
                    let p = self.launch(
                        next,
                        recursive_base,
                        "",
                        &st.base,
                        &st.source,
                        env.deps,
                        env.stack,
                        st.rab.as_deref(),
                        &current_scope,
                    )?;
                    self.spawn(p, pending)?;
                    return Ok(());
                }
                continue;
            } else if is_dynamic {
                // Draft-2020+: $dynamicRef
                let target_has_dynamic = !frag.is_empty()
                    && self
                        .index
                        .get(resource.as_ref())
                        .and_then(|e| e.fragments.get(frag))
                        .is_some_and(|f| f.dynamic);
                let dynamic_target = if target_has_dynamic {
                    current_scope
                        .as_ref()
                        .and_then(|s| s.get(frag))
                        .and_then(|v| v.first())
                        .copied()
                } else {
                    None
                };
                let dynamic_base =
                    dynamic_target.map(|t| self.a.get_str(t, "_baseUri").unwrap_or_default());
                let resolve_resource = dynamic_base.as_deref().unwrap_or(&resource);
                if let Some(t) = dynamic_target
                    && (resolve_resource == st.base.as_ref()
                        || env.stack.contains(resolve_resource))
                {
                    if !seen_refs.contains(reference.as_ref()) {
                        self.merge(next, &Val::Obj(t), resolve_resource, "", None)?;
                        seen_refs.insert(reference.into_owned());
                    }
                    continue;
                }
                if !base_uri.is_empty() || target_has_dynamic {
                    if self.merge_if_in_stack(
                        next,
                        &st,
                        &current_scope,
                        env,
                        &mut seen_refs,
                        &reference,
                        resolve_resource,
                        frag,
                    )? {
                        continue;
                    }
                    let p = self.launch(
                        next,
                        resolve_resource,
                        frag,
                        &st.base,
                        &st.source,
                        env.deps,
                        env.stack,
                        st.rab.as_deref(),
                        &current_scope,
                    )?;
                    self.spawn(p, pending)?;
                    return Ok(());
                }
            } else if !base_uri.is_empty() {
                // normal $ref with external baseUri
                if self.merge_if_in_stack(
                    next,
                    &st,
                    &current_scope,
                    env,
                    &mut seen_refs,
                    &reference,
                    &resource,
                    frag,
                )? {
                    continue;
                }
                let p = self.launch(
                    next,
                    base_uri,
                    frag,
                    &st.base,
                    &st.source,
                    env.deps,
                    env.stack,
                    st.rab.as_deref(),
                    &current_scope,
                )?;
                self.spawn(p, pending)?;
                return Ok(());
            }
            // local $ref or $dynamicRef
            if !seen_refs.contains(reference.as_ref()) {
                let parent = env.parent.clone();
                let clone = (is_dynamic && current_scope.is_some()).then_some(CloneCtx {
                    base: &st.base,
                    rab: st.rab.as_deref(),
                    scope: &current_scope,
                    draft: st.draft,
                    stack: env.stack,
                });
                self.merge(next, &parent, &st.base, frag, clone)?;
                seen_refs.insert(reference.into_owned());
            }
        }
        let base = self
            .a
            .get_str(next, "_baseUri")
            .filter(|s| !s.is_empty())
            .unwrap_or(st.base);
        let source = self
            .a
            .get_str(next, "_sourceUri")
            .filter(|s| !s.is_empty())
            .unwrap_or(st.source);
        self.child_nodes(next, false, |n| {
            walk.push(Item {
                node: n,
                base: base.clone(),
                source: source.clone(),
                rab: st.rab.clone(),
                scope: current_scope.clone(),
                draft: st.draft,
                sib: None,
            });
        });
        Ok(())
    }

    /// `_rewriteRefWithSiblingsToAllOf`.
    fn rewrite_ref_with_siblings_to_all_of(&mut self, node: SchemaRef) {
        let siblings = self.a.new_obj();
        for k in self.a.js_keys(node) {
            if !NON_CONSTRAINT.contains(&&*k)
                && let Some(v) = self.a.obj_mut(node).shift_remove(&k)
            {
                self.a.obj_mut(siblings).insert(k, v);
            }
        }
        let g = |a: &Arena, k: &str| a.get(node, k).cloned();
        let ref_value = [
            g(&self.a, "$dynamicRef"),
            g(&self.a, "$recursiveRef"),
            g(&self.a, "$ref"),
        ]
        .into_iter()
        .flatten()
        .find(|v| *v != Val::Null);
        let Some(Val::Str(ref_value)) = ref_value else {
            return;
        };
        let key = if self.a.get(node, "$dynamicRef").is_some_and(Val::truthy) {
            "$dynamicRef"
        } else if self.a.get(node, "$recursiveRef").is_some_and(Val::truthy) {
            "$recursiveRef"
        } else {
            "$ref"
        };
        let first = self.a.new_obj();
        self.a.set(first, key, Val::Str(ref_value));
        let arr = self.a.new_arr(vec![Val::Obj(first), Val::Obj(siblings)]);
        self.a.set(node, "allOf", Val::Arr(arr));
        for k in ["$dynamicRef", "$recursiveRef", "$ref"] {
            self.a.obj_mut(node).shift_remove(k);
        }
    }
}

/// `s.split('#', 2)`: the first two pieces (a third `#` and the rest are dropped).
fn split2(s: &str) -> (&str, &str) {
    let mut it = s.split('#');
    let a = it.next().unwrap_or("");
    let b = it.next().unwrap_or("");
    (a, b)
}

fn canonical_index(key: &str) -> Option<usize> {
    if key.is_empty()
        || (key.len() > 1 && key.starts_with('0'))
        || !key.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    key.parse().ok()
}

/// `normalizeSchemaDraftUri`.
fn normalize_schema_draft_uri(uri: &str) -> String {
    let s = oxyaml_syntax::js_trim(uri);
    let s = s.split('#').next().unwrap_or(s);
    normalize_id(s).trim_end_matches('/').to_owned()
}

/// `knownSchemaDraftFromUri`: the ids are `ajv.defaultMeta()` normalized.
fn known_draft(s: &str) -> Option<u8> {
    match s {
        "https://json-schema.org/draft-04/schema" => Some(DRAFT_4),
        "https://json-schema.org/draft-07/schema" => Some(DRAFT_7),
        "https://json-schema.org/draft/2019-09/schema" => Some(DRAFT_2019),
        "https://json-schema.org/draft/2020-12/schema" => Some(DRAFT_2020),
        _ => None,
    }
}

/// `_resolveLocalSiblingFromRemoteUri`: for a schema read from a file, `https://host/dir/x.json` is first tried as
/// `x.json` next to it.
fn resolve_local_sibling(parent_source: &str, resolved: &str) -> Option<String> {
    let parent = Url::parse(parent_source).ok()?;
    let target = Url::parse(resolved).ok()?;
    if parent.scheme() != "file" || !matches!(target.scheme(), "http" | "https") {
        return None;
    }
    let name = target
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())?;
    let dir = parent.path().rsplit_once('/').map_or("", |(d, _)| d);
    let mut out = parent.clone();
    out.set_path(&format!("{dir}/{name}"));
    out.set_query(target.query());
    out.set_fragment(target.fragment());
    Some(out.into())
}

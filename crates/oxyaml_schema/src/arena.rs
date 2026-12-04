//! The generic arena the resolver works on: yls mutates plain JS objects (`_merge` copies keys of the `$ref` target into
//! the referencing node and shares sub-objects by reference), so every JSON object and array lives in an arena and
//! is addressed by index. Shared references and cycles are then plain indices.

use std::collections::HashMap;
use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::{Number, Value};

/// The index of an object node of a [`crate::Schema`] arena (a schema, or a map of schemas such as `properties`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct SchemaRef(u32);

impl SchemaRef {
    #[must_use]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// The index of an array node of a [`crate::Schema`] arena.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct ArrRef(u32);

/// A JSON value whose objects and arrays are arena indices.
#[derive(Clone, PartialEq, Debug)]
pub enum Val {
    Null,
    Bool(bool),
    Num(Number),
    Str(Arc<str>),
    Obj(SchemaRef),
    Arr(ArrRef),
}

impl Val {
    /// JS truthiness.
    #[must_use]
    pub fn truthy(&self) -> bool {
        match self {
            Val::Null => false,
            Val::Bool(b) => *b,
            Val::Num(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
            Val::Str(s) => !s.is_empty(),
            Val::Obj(_) | Val::Arr(_) => true,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn str(s: &str) -> Val {
        Val::Str(Arc::from(s))
    }

    /// A string value, for tests and callers that build expectations.
    #[must_use]
    pub fn str_for_test(s: &str) -> Val {
        Val::str(s)
    }
}

/// The keys of one object, in insertion order (JS order is applied by [`Arena::js_keys`]).
pub type Map = IndexMap<Arc<str>, Val, crate::fast::State>;

#[derive(Default, Debug, Clone)]
pub struct Arena {
    objs: Vec<Map>,
    arrs: Vec<Vec<Val>>,
}

impl Arena {
    pub(crate) fn new_obj(&mut self) -> SchemaRef {
        self.new_obj_from(Map::default())
    }

    pub(crate) fn new_obj_from(&mut self, map: Map) -> SchemaRef {
        let id = u32::try_from(self.objs.len()).expect("arena holds fewer than 2^32 objects");
        self.objs.push(map);
        SchemaRef(id)
    }

    pub(crate) fn set_arr(&mut self, r: ArrRef, items: Vec<Val>) {
        self.arrs[r.0 as usize] = items;
    }

    pub(crate) fn new_arr(&mut self, items: Vec<Val>) -> ArrRef {
        let id = u32::try_from(self.arrs.len()).expect("arena holds fewer than 2^32 arrays");
        self.arrs.push(items);
        ArrRef(id)
    }

    /// The keys and values of an object node.
    #[must_use]
    pub fn obj(&self, r: SchemaRef) -> &Map {
        &self.objs[r.0 as usize]
    }

    pub(crate) fn obj_mut(&mut self, r: SchemaRef) -> &mut Map {
        &mut self.objs[r.0 as usize]
    }

    /// The items of an array node.
    #[must_use]
    pub fn arr(&self, r: ArrRef) -> &[Val] {
        &self.arrs[r.0 as usize]
    }

    /// Number of object nodes (for tests and statistics).
    #[must_use]
    pub fn obj_count(&self) -> usize {
        self.objs.len()
    }

    pub(crate) fn get(&self, r: SchemaRef, key: &str) -> Option<&Val> {
        self.obj(r).get(key)
    }

    pub(crate) fn get_truthy(&self, r: SchemaRef, key: &str) -> Option<Val> {
        self.get(r, key).filter(|v| v.truthy()).cloned()
    }

    pub(crate) fn get_str(&self, r: SchemaRef, key: &str) -> Option<Arc<str>> {
        match self.get(r, key) {
            Some(Val::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }

    /// `obj[key] = val` (an existing key keeps its position).
    pub(crate) fn set(&mut self, r: SchemaRef, key: &str, val: Val) {
        self.obj_mut(r).insert(Arc::from(key), val);
    }

    /// The keys in JS own-property order: array indices ascending first, then the others in insertion order.
    #[must_use]
    pub fn js_keys(&self, r: SchemaRef) -> Vec<Arc<str>> {
        let map = self.obj(r);
        let mut keys = Vec::with_capacity(map.len());
        keys.extend(js_entries(map).map(|(key, _)| key.clone()));
        keys
    }

    /// `schemaMapValues`: `Object.values` for an object or array.
    pub(crate) fn values_of(&self, v: &Val) -> impl Iterator<Item = &Val> {
        let (object, items) = match v {
            Val::Obj(o) => (Some(self.obj(*o)), &[][..]),
            Val::Arr(a) => (None, self.arr(*a)),
            _ => (None, &[][..]),
        };
        object
            .into_iter()
            .flat_map(js_entries)
            .map(|(_, value)| value)
            .chain(items)
    }

    /// Copies own properties absent from the target, in JS enumeration order.
    pub(crate) fn copy_missing(
        &mut self,
        target: SchemaRef,
        source: SchemaRef,
        skip: Option<&str>,
    ) {
        if let Ok([target, source]) = self.objs.get_disjoint_mut([target.index(), source.index()]) {
            for (key, value) in js_entries(source) {
                if skip != Some(key.as_ref()) {
                    target.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
        }
    }

    /// Adds a `serde_json` value (depth is bounded by `serde_json`'s own parser limit of 128).
    pub(crate) fn add_json(&mut self, v: &Value) -> Val {
        match v {
            Value::Null => Val::Null,
            Value::Bool(b) => Val::Bool(*b),
            Value::Number(n) => Val::Num(n.clone()),
            Value::String(s) => Val::str(s),
            Value::Array(items) => {
                let items = items.iter().map(|i| self.add_json(i)).collect();
                Val::Arr(self.new_arr(items))
            }
            Value::Object(map) => {
                let mut m = Map::with_capacity_and_hasher(map.len(), crate::fast::State::default());
                for (k, x) in map {
                    let x = self.add_json(x);
                    m.insert(Arc::from(k.as_str()), x);
                }
                Val::Obj(self.new_obj_from(m))
            }
        }
    }

    /// yls `_cloneSchema(value, new Map())`: a deep copy that keeps sharing and cycles (iterative, so a deep schema
    /// cannot overflow the stack), bounded by `limit` work steps and arena nodes.
    pub(crate) fn clone_deep(&mut self, root: &Val, work: &mut u64, limit: u64) -> Option<Val> {
        enum Pending {
            Obj(SchemaRef, SchemaRef),
            Arr(ArrRef, ArrRef),
        }
        let mut seen_obj: HashMap<SchemaRef, SchemaRef> = HashMap::new();
        let mut seen_arr: HashMap<ArrRef, ArrRef> = HashMap::new();
        let mut work_stack: Vec<Pending> = Vec::new();
        let mut map = |this: &mut Arena,
                       v: &Val,
                       work_stack: &mut Vec<Pending>,
                       work: &mut u64|
         -> Option<Val> {
            *work = work.saturating_add(1);
            if *work > limit || (this.objs.len() + this.arrs.len()) as u64 > limit {
                return None;
            }
            match v {
                Val::Obj(o) => {
                    if let Some(n) = seen_obj.get(o) {
                        return Some(Val::Obj(*n));
                    }
                    let n = this.new_obj();
                    seen_obj.insert(*o, n);
                    work_stack.push(Pending::Obj(*o, n));
                    Some(Val::Obj(n))
                }
                Val::Arr(a) => {
                    if let Some(n) = seen_arr.get(a) {
                        return Some(Val::Arr(*n));
                    }
                    let n = this.new_arr(Vec::new());
                    seen_arr.insert(*a, n);
                    work_stack.push(Pending::Arr(*a, n));
                    Some(Val::Arr(n))
                }
                other => Some(other.clone()),
            }
        };
        let out = map(self, root, &mut work_stack, work)?;
        while let Some(p) = work_stack.pop() {
            match p {
                Pending::Obj(src, dst) => {
                    let entries: Vec<(Arc<str>, Val)> = self
                        .obj(src)
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    for (k, v) in entries {
                        let nv = map(self, &v, &mut work_stack, work)?;
                        self.obj_mut(dst).insert(k, nv);
                    }
                }
                Pending::Arr(src, dst) => {
                    let items = self.arr(src).to_vec();
                    let mut out_items = Vec::with_capacity(items.len());
                    for v in items {
                        out_items.push(map(self, &v, &mut work_stack, work)?);
                    }
                    self.arrs[dst.0 as usize] = out_items;
                }
            }
        }
        Some(out)
    }

    /// JS `String(v)` as far as ids and anchors need it.
    pub(crate) fn js_string(&self, v: &Val) -> String {
        match v {
            Val::Null => "null".to_owned(),
            Val::Bool(b) => b.to_string(),
            Val::Num(n) => n
                .as_f64()
                .map_or_else(|| n.to_string(), oxyaml_syntax::number_to_string),
            Val::Str(s) => s.to_string(),
            Val::Obj(_) => "[object Object]".to_owned(),
            Val::Arr(a) => self
                .arr(*a)
                .iter()
                .map(|x| match x {
                    Val::Null => String::new(),
                    Val::Obj(_) | Val::Arr(_) => self.js_string(x),
                    other => self.js_string(other),
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

/// Borrowed entries in JS own-property order.
pub(crate) fn js_entries(map: &Map) -> impl Iterator<Item = (&Arc<str>, &Val)> {
    let mut indexed: Vec<_> = map
        .iter()
        .filter_map(|(key, value)| array_index(key).map(|index| (index, (key, value))))
        .collect();
    indexed.sort_unstable_by_key(|(index, _)| *index);
    let has_indices = !indexed.is_empty();
    indexed.into_iter().map(|(_, entry)| entry).chain(
        map.iter()
            .filter(move |(key, _)| !has_indices || array_index(key).is_none()),
    )
}

/// A canonical array index key (`"0"`, `"17"`; not `"01"` or `"-1"`), which JS orders before other keys.
fn array_index(k: &str) -> Option<u32> {
    if k.is_empty() || (k.len() > 1 && k.starts_with('0')) || !k.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    k.parse::<u32>().ok().filter(|i| *i != u32::MAX)
}

//! `validateObjectNode` and the `apply*` object keywords of `baseValidator.js`.

use crate::fast::{Map as HashMap, Set as HashSet};

use oxyaml_syntax::{AstId, AstKind, JsValue, TextSize, number_to_string};

use super::problem::{
    ERROR_CODE_PROPERTY_EXPECTED, ProblemData, ProblemType, l10n, warning_message,
};
use super::value::key_string;
use super::{Collector, Ctx, Res, Site};
use crate::Val;

/// yls's `seenKeys` (key to value node) and `unprocessedProperties` (the keys in the order yls collects them).
#[derive(Default, Debug)]
pub(crate) struct Seen {
    map: HashMap<String, Option<AstId>>,
    order: Vec<String>,
}

impl Seen {
    /// `seenKeys[key]` when truthy: the value node.
    pub fn get(&self, key: &str) -> Option<AstId> {
        self.map.get(key).copied().flatten()
    }

    /// `Object.keys(seenKeys)`: integer-like keys ascending, then the others in insertion order.
    pub fn keys(&self) -> Vec<&str> {
        let mut seen = HashSet::default();
        let mut index: Vec<(u32, &str)> = Vec::new();
        let mut rest: Vec<&str> = Vec::new();
        for k in &self.order {
            if !seen.insert(k.as_str()) {
                continue;
            }
            match k.parse::<u32>() {
                Ok(n) if n != u32::MAX && n.to_string() == *k => index.push((n, k)),
                _ => rest.push(k),
            }
        }
        index.sort_unstable();
        index.into_iter().map(|(_, k)| k).chain(rest).collect()
    }

    /// `seenKeys[key] !== undefined`: a key without a value is present (its value node is `null` upstream).
    pub fn has(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }
}

impl Ctx<'_, '_> {
    /// `collectSeenKeys(node)`, which `validateObjectNode` repeats inline: keys are popped from the end, and a
    /// `<<` merge key contributes the properties of the object(s) it merges.
    pub fn collect_seen_keys(&mut self, node: AstId) -> Seen {
        let mut stack: Vec<AstId> = match &self.n(node).kind {
            AstKind::Object { properties } => properties.clone(),
            _ => Vec::new(),
        };
        let mut seen = Seen::default();
        while let Some(p) = stack.pop() {
            if !self.charge(1) {
                break;
            }
            let AstKind::Property { key, value } = &self.n(p).kind else {
                continue;
            };
            let is_merge = matches!(
                key.and_then(|k| self.n(k).kind.js_value()),
                Some(JsValue::String(ref s)) if s == "<<"
            );
            if let (true, Some(v)) = (is_merge, value) {
                match &self.n(*v).kind {
                    AstKind::Object { properties } => stack.extend(properties.iter().copied()),
                    AstKind::Array { items } => {
                        for item in items {
                            if let AstKind::Object { properties } = &self.n(*item).kind {
                                stack.extend(properties.iter().copied());
                            }
                        }
                    }
                    _ => {}
                }
            } else {
                let name = key_string(self.ast, *key);
                seen.map.insert(name.clone(), *value);
                seen.order.push(name);
            }
        }
        seen
    }

    /// yls `validateObjectNode`.
    pub fn validate_object_node(&mut self, site: Site, res: &mut Res, collector: &mut Collector) {
        let seen = self.collect_seen_keys(site.node);
        let mut done: HashSet<String> = HashSet::default();
        let hooks = self.hooks;
        self.apply_required(site, res, &seen);
        self.apply_properties(site, res, collector, &seen, &mut done);
        self.apply_pattern_properties(site, res, collector, &seen, &mut done);
        self.apply_additional_properties(site, res, collector, &seen, &done);
        self.apply_property_count(site, res);
        hooks.apply_dependencies(self, site, res, collector, &seen);
        self.apply_property_names(site, res);
    }

    fn apply_required(&mut self, site: Site, res: &mut Res, seen: &Seen) {
        let kw = self.kw(site.schema);
        let Some(Val::Arr(required)) = kw.get("required") else {
            return;
        };
        for name in self.schema.items(*required) {
            if !self.charge(1) {
                break;
            }
            let name = self.js_string(name);
            if seen.has(&name) {
                continue;
            }
            let node = self.n(site.node);
            let key_node = node.parent.map(|p| self.n(p)).and_then(|p| match &p.kind {
                AstKind::Property { key: Some(k), .. } => Some(self.n(*k)),
                _ => None,
            });
            let (offset, length) =
                key_node.map_or((node.offset, TextSize::new(1)), |k| (k.offset, k.length));
            let custom = kw.text("errorMessage");
            let custom_message = custom.is_some();
            let message = custom.unwrap_or_else(|| {
                warning_message(
                    ProblemType::MissingRequiredProp,
                    std::slice::from_ref(&name),
                )
            });
            let mut p = self.problem_at(site.schema, site.original, offset, length, message);
            p.kind = Some(ProblemType::MissingRequiredProp);
            p.args = vec![name];
            p.custom_message = custom_message;
            res.problems.push(p);
        }
    }

    /// The problem of a `false` schema on a present property: on the property's key.
    fn push_not_allowed(&mut self, site: Site, res: &mut Res, name: &str, child: AstId) {
        let parent = self.n(child).parent.unwrap_or(child);
        let key = match &self.n(parent).kind {
            AstKind::Property { key: Some(k), .. } => *k,
            _ => parent,
        };
        let (offset, length) = (self.n(key).offset, self.n(key).length);
        let message = self
            .kw(site.schema)
            .text("errorMessage")
            .unwrap_or_else(|| l10n("Property {0} is not allowed.", &[name]));
        let p = self.problem_at(site.schema, site.original, offset, length, message);
        res.problems.push(p);
    }

    /// Validates `child` against a property-like sub-schema value and merges it as `mergePropertyMatch(_, false)`.
    fn validate_property(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        child: AstId,
        sub: &Val,
        set_url: bool,
    ) {
        let mut pr = self.new_result();
        if let Some(s) = self.raw_schema(sub) {
            if set_url {
                let url = self
                    .url_of(site.schema)
                    .or_else(|| self.url_of(site.original));
                self.set_url(s, url);
            }
            self.validate_node(child, s, site.schema, &mut pr, collector);
        }
        self.charge(pr.work_cost());
        res.merge_property_match(&mut pr, false);
        res.merge_enum_values(&pr, self.schema.arena());
    }

    fn apply_properties(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
        done: &mut HashSet<String>,
    ) {
        let kw = self.kw(site.schema);
        let Some(Val::Obj(props)) = kw.truthy("properties") else {
            return;
        };
        let arena = self.schema.arena();
        for name in arena.js_keys(*props) {
            if !self.charge(1) {
                break;
            }
            done.insert(name.to_string());
            let Some(sub) = arena.obj(*props).get(&name) else {
                continue;
            };
            let Some(child) = seen.get(&name) else {
                continue;
            };
            if self.tracks_evaluated() {
                res.add_evaluated_property(&name);
            }
            match sub {
                Val::Bool(false) => self.push_not_allowed(site, res, &name, child),
                Val::Bool(true) => {
                    res.properties_matches = res.properties_matches.saturating_add(1);
                    res.properties_value_matches = res.properties_value_matches.saturating_add(1);
                }
                _ => self.validate_property(site, res, collector, child, sub, true),
            }
        }
    }

    fn apply_pattern_properties(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
        done: &mut HashSet<String>,
    ) {
        let kw = self.kw(site.schema);
        let Some(Val::Obj(patterns)) = kw.truthy("patternProperties") else {
            return;
        };
        let arena = self.schema.arena();
        for pattern in arena.js_keys(*patterns) {
            if self.limit_exceeded() {
                break;
            }
            let names: Vec<String> = seen
                .order
                .iter()
                .filter(|n| !done.contains(*n))
                .cloned()
                .collect();
            for name in names {
                if !self.charge(1) {
                    return;
                }
                match self.regex_match(&pattern, &name) {
                    None => break,
                    Some(false) => continue,
                    Some(true) => {}
                }
                done.insert(name.clone());
                let Some(child) = seen.get(&name) else {
                    continue;
                };
                if self.tracks_evaluated() {
                    res.add_evaluated_property(&name);
                }
                let Some(sub) = arena.obj(*patterns).get(&pattern) else {
                    continue;
                };
                match sub {
                    Val::Bool(false) => self.push_not_allowed(site, res, &name, child),
                    Val::Bool(true) => {
                        res.properties_matches = res.properties_matches.saturating_add(1);
                        res.properties_value_matches =
                            res.properties_value_matches.saturating_add(1);
                    }
                    _ => self.validate_property(site, res, collector, child, sub, false),
                }
            }
        }
    }

    fn apply_additional_properties(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
        done: &HashSet<String>,
    ) {
        let kw = self.kw(site.schema);
        let additional = kw.get("additionalProperties");
        let unprocessed = || seen.order.iter().filter(|n| !done.contains(*n));
        if let Some(sub @ (Val::Obj(_) | Val::Null | Val::Arr(_))) = additional {
            for name in unprocessed() {
                if !self.charge(1) {
                    break;
                }
                let Some(child) = seen.get(name) else {
                    continue;
                };
                if self.tracks_evaluated() {
                    res.add_evaluated_property(name);
                }
                self.validate_property(site, res, collector, child, sub, false);
            }
            return;
        }
        if matches!(additional, Some(Val::Bool(true))) {
            if self.tracks_evaluated() {
                for name in unprocessed() {
                    if seen.get(name).is_some() {
                        res.add_evaluated_property(name);
                    }
                }
            }
            return;
        }
        let forbid = matches!(additional, Some(Val::Bool(false)))
            || (kw.string("type") == Some("object")
                && additional.is_none()
                && self.options().disable_additional_properties);
        if !forbid || unprocessed().next().is_none() {
            return;
        }
        let arena = self.schema.arena();
        let possible: Vec<String> = match kw.get("properties") {
            Some(Val::Obj(props)) => arena
                .js_keys(*props)
                .iter()
                .filter(|key| {
                    if seen.get(key).is_some() {
                        return false;
                    }
                    let hidden = match arena.obj(*props).get(&***key) {
                        Some(Val::Obj(p)) => {
                            let n = self.schema.node(*p);
                            n.get("doNotSuggest").is_some_and(Val::truthy)
                                || n.get("deprecationMessage").is_some_and(Val::truthy)
                        }
                        _ => false,
                    };
                    !hidden
                })
                .map(ToString::to_string)
                .collect(),
            _ => Vec::new(),
        };
        for name in unprocessed() {
            let Some(child) = seen.get(name) else {
                continue;
            };
            let mut property = if matches!(self.n(child).kind, AstKind::Property { .. }) {
                child
            } else {
                self.n(child).parent.unwrap_or(child)
            };
            if let AstKind::Object { properties } = &self.n(property).kind {
                property = properties.first().copied().unwrap_or(property);
            }
            let key = match &self.n(property).kind {
                AstKind::Property { key: Some(k), .. } => *k,
                _ => property,
            };
            let (offset, length) = (self.n(key).offset, self.n(key).length);
            let message = kw
                .text("errorMessage")
                .unwrap_or_else(|| l10n("Property {0} is not allowed.", &[name]));
            let mut p = self.problem_at(site.schema, site.original, offset, length, message);
            p.code = ERROR_CODE_PROPERTY_EXPECTED;
            if !possible.is_empty() {
                p.data = ProblemData::Properties(possible.clone());
            }
            res.problems.push(p);
        }
    }

    fn apply_property_count(&mut self, site: Site, res: &mut Res) {
        let kw = self.kw(site.schema);
        let AstKind::Object { properties } = &self.n(site.node).kind else {
            return;
        };
        let count = properties.len() as f64;
        if let Some(max) = kw.num("maxProperties")
            && count > max
        {
            let m = l10n(
                "Object has more properties than limit of {0}.",
                &[&number_to_string(max)],
            );
            res.problems.push(self.problem_on_node(site, m));
        }
        if let Some(min) = kw.num("minProperties")
            && count < min
        {
            let m = l10n(
                "Object has fewer properties than the required number of {0}",
                &[&number_to_string(min)],
            );
            res.problems.push(self.problem_on_node(site, m));
        }
    }

    /// yls `BaseValidator.applyDependencies` (the `dependencies` keyword).
    pub fn base_apply_dependencies(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        let kw = self.kw(site.schema);
        let Some(Val::Obj(deps)) = kw.truthy("dependencies") else {
            return;
        };
        let arena = self.schema.arena();
        for key in arena.js_keys(*deps) {
            if !self.charge(1) {
                break;
            }
            if seen.get(&key).is_none() {
                continue;
            }
            let Some(dep) = arena.obj(*deps).get(&*key) else {
                continue;
            };
            if let Val::Arr(required) = dep {
                for req in self.schema.items(*required) {
                    let req = self.js_string(req);
                    if seen.get(&req).is_none() {
                        let m = l10n(
                            "Object is missing property {0} required by property {1}.",
                            &[&req, &key],
                        );
                        res.problems.push(self.problem_on_node(site, m));
                    } else {
                        res.properties_value_matches =
                            res.properties_value_matches.saturating_add(1);
                    }
                }
            } else if let Some(sub) = self.as_schema(dep) {
                self.enter_combinator();
                let mut pr = self.new_result();
                self.validate_node(site.node, sub, site.schema, &mut pr, collector);
                self.leave_combinator();
                self.charge(pr.work_cost());
                res.merge_property_match(&mut pr, true);
                res.merge_enum_values(&pr, arena);
            }
        }
    }

    fn apply_property_names(&mut self, site: Site, res: &mut Res) {
        let kw = self.kw(site.schema);
        let Some(names) = kw.get("propertyNames") else {
            return;
        };
        let Some(sub) = self.as_schema(names) else {
            return;
        };
        let AstKind::Object { properties } = &self.n(site.node).kind else {
            return;
        };
        for p in properties {
            if self.limit_exceeded() {
                break;
            }
            if let AstKind::Property { key: Some(k), .. } = &self.n(*p).kind {
                self.validate_node_into(*k, sub, site.schema, res, &mut Collector::NoOp);
            }
        }
    }
}

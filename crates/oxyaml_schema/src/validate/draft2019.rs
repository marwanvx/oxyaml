//! yls `draft2019Validator.js` (`Draft2019Validator`) and `draft2020Validator.js` (`Draft2020Validator`, which extends it).

use crate::fast::Set as HashSet;

use oxyaml_syntax::{AstKind, TextSize, number_to_string};

use super::drafts::{DraftHooks, NumberLimits, SchemaDraft};
use super::problem::{ERROR_CODE_PROPERTY_EXPECTED, l10n};
use super::{Collector, Ctx, Kw, Res, Seen, Site};
use crate::Val;

/// yls `Draft2019Validator`: `minContains`/`maxContains`, `dependentRequired`/`dependentSchemas`, `unevaluated*`.
pub(super) struct Draft2019;

/// yls `Draft2020Validator`: `prefixItems`, and `contains` marks the items it matched as evaluated.
pub(super) struct Draft2020;

fn number_limits(kw: &Kw<'_>) -> NumberLimits {
    // Both extend Draft07Validator, whose limits are numeric exclusive bounds.
    let exclusive_minimum = kw.num("exclusiveMinimum");
    let exclusive_maximum = kw.num("exclusiveMaximum");
    NumberLimits {
        minimum: exclusive_minimum.map_or_else(|| kw.num("minimum"), |_| None),
        maximum: exclusive_maximum.map_or_else(|| kw.num("maximum"), |_| None),
        exclusive_minimum,
        exclusive_maximum,
    }
}

impl DraftHooks for Draft2019 {
    fn draft(&self) -> SchemaDraft {
        SchemaDraft::V2019_09
    }

    fn number_limits(&self, kw: &Kw<'_>) -> NumberLimits {
        number_limits(kw)
    }

    fn tracks_evaluated(&self) -> bool {
        true
    }

    fn collects_seen_keys(&self) -> bool {
        true
    }

    fn apply_contains(&self, cx: &mut Ctx<'_, '_>, site: Site, res: &mut Res) {
        cx.apply_contains_counted(site, res, false);
    }

    fn apply_dependencies(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        cx.base_apply_dependencies(site, res, collector, seen);
        cx.apply_dependent_keywords(site, res, collector, seen);
    }

    fn apply_unevaluated_properties(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        cx.apply_unevaluated_properties(site, res, collector, seen);
    }

    fn apply_unevaluated_items(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        cx.apply_unevaluated_items(site, res, collector);
    }
}

impl DraftHooks for Draft2020 {
    fn draft(&self) -> SchemaDraft {
        SchemaDraft::V2020_12
    }

    fn number_limits(&self, kw: &Kw<'_>) -> NumberLimits {
        number_limits(kw)
    }

    fn tracks_evaluated(&self) -> bool {
        true
    }

    fn collects_seen_keys(&self) -> bool {
        true
    }

    fn validate_array_node(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        cx.validate_array_node_2020(site, res, collector);
    }

    fn apply_contains(&self, cx: &mut Ctx<'_, '_>, site: Site, res: &mut Res) {
        cx.apply_contains_counted(site, res, true);
    }

    fn apply_dependencies(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        Draft2019.apply_dependencies(cx, site, res, collector, seen);
    }

    fn apply_unevaluated_properties(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        cx.apply_unevaluated_properties(site, res, collector, seen);
    }

    fn apply_unevaluated_items(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        cx.apply_unevaluated_items(site, res, collector);
    }
}

impl Ctx<'_, '_> {
    /// `Draft2019Validator.applyContains`; with `mark_evaluated`, `Draft2020Validator.applyContains`.
    fn apply_contains_counted(&mut self, site: Site, res: &mut Res, mark_evaluated: bool) {
        let kw = self.kw(site.schema);
        let Some(sub) = kw.get("contains").and_then(|v| self.as_schema(v)) else {
            return;
        };
        let min = kw.num("minContains").unwrap_or(1.0);
        let max = kw.num("maxContains");
        let items = self.array_items(site.node);
        if mark_evaluated {
            res.evaluated_items_of(site.node);
        }
        let mut count = 0.0_f64;
        self.enter_combinator();
        for (i, item) in items.iter().enumerate() {
            if self.limit_exceeded() {
                break;
            }
            let mut ir = self.new_result();
            self.validate_node(*item, sub, site.schema, &mut ir, &mut Collector::NoOp);
            if !ir.has_problems() {
                if mark_evaluated {
                    res.evaluated_items_of(site.node).insert(i);
                }
                count += 1.0;
                if max.is_some_and(|m| count > m) {
                    break;
                }
            }
        }
        self.leave_combinator();
        if self.limit_exceeded() {
            return;
        }
        if count < min {
            let m = kw.text("errorMessage").unwrap_or_else(|| {
                l10n(
                    "Array has too few items matching \"contains\". Expected {0} or more.",
                    &[&number_to_string(min)],
                )
            });
            res.problems.push(self.problem_on_node(site, m));
        }
        if let Some(max) = max
            && count > max
        {
            let m = kw.text("errorMessage").unwrap_or_else(|| {
                l10n(
                    "Array has too many items matching \"contains\". Expected {0} or fewer.",
                    &[&number_to_string(max)],
                )
            });
            res.problems.push(self.problem_on_node(site, m));
        }
    }

    /// `dependentRequired` and `dependentSchemas` of `Draft2019Validator.applyDependencies`.
    fn apply_dependent_keywords(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        let kw = self.kw(site.schema);
        let arena = self.schema.arena();
        // shortcut: an array as `dependentRequired`/`dependentSchemas` (yls iterates its indices) is ignored.
        if let Some(Val::Obj(deps)) = kw.truthy("dependentRequired") {
            for prop in arena.js_keys(*deps) {
                if !self.charge(1) {
                    break;
                }
                if seen.get(&prop).is_none() {
                    continue;
                }
                let Some(Val::Arr(required)) = arena.obj(*deps).get(&*prop) else {
                    continue;
                };
                for req in self.schema.items(*required) {
                    let req = self.js_string(req);
                    if seen.get(&req).is_none() {
                        let m = l10n(
                            "Object is missing property {0} required by property {1}.",
                            &[&req, &prop],
                        );
                        res.problems.push(self.problem_on_node(site, m));
                    } else {
                        res.properties_value_matches =
                            res.properties_value_matches.saturating_add(1);
                    }
                }
            }
        }
        if let Some(Val::Obj(deps)) = kw.truthy("dependentSchemas") {
            self.enter_combinator();
            for prop in arena.js_keys(*deps) {
                if !self.charge(1) {
                    break;
                }
                if seen.get(&prop).is_none() {
                    continue;
                }
                let Some(sub) = arena.obj(*deps).get(&*prop).and_then(|v| self.as_schema(v)) else {
                    continue;
                };
                let mut pr = self.new_result();
                self.validate_node(site.node, sub, site.schema, &mut pr, collector);
                self.charge(pr.work_cost());
                res.merge_property_match(&mut pr, true);
                res.merge_enum_values(&pr, arena);
            }
            self.leave_combinator();
        }
    }

    /// `Draft2019Validator.applyUnevaluatedProperties`.
    fn apply_unevaluated_properties(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        seen: &Seen,
    ) {
        let kw = self.kw(site.schema);
        let Some(unevaluated) = kw.get("unevaluatedProperties") else {
            return;
        };
        let evaluated = res
            .evaluated_properties
            .get_or_insert_with(HashSet::default);
        let remaining: Vec<&str> = seen
            .keys()
            .into_iter()
            .filter(|k| !evaluated.contains(*k))
            .collect();
        if remaining.is_empty() {
            return;
        }
        match unevaluated {
            Val::Bool(false) => {
                for name in remaining {
                    let Some(child) = seen.get(name) else {
                        continue;
                    };
                    let property = if matches!(self.n(child).kind, AstKind::Property { .. }) {
                        Some(child)
                    } else {
                        self.n(child).parent
                    };
                    let Some(AstKind::Property { key: Some(key), .. }) =
                        property.map(|p| &self.n(p).kind)
                    else {
                        continue;
                    };
                    let (offset, length) = (self.n(*key).offset, self.n(*key).length);
                    let m = kw
                        .text("errorMessage")
                        .unwrap_or_else(|| l10n("Property {0} is not allowed.", &[name]));
                    let mut p = self.problem_at(site.schema, site.original, offset, length, m);
                    p.code = ERROR_CODE_PROPERTY_EXPECTED;
                    res.problems.push(p);
                    res.add_evaluated_property(name);
                }
            }
            Val::Bool(true) => {
                for name in remaining {
                    res.add_evaluated_property(name);
                }
            }
            other => {
                let Some(sub) = self.as_schema(other) else {
                    return;
                };
                for name in remaining {
                    if self.limit_exceeded() {
                        break;
                    }
                    let Some(child) = seen.get(name) else {
                        continue;
                    };
                    let value = match &self.n(child).kind {
                        AstKind::Property { value, .. } => *value,
                        _ => Some(child),
                    };
                    let Some(value) = value else {
                        continue;
                    };
                    let mut sr = self.new_result();
                    self.validate_node(value, sub, site.schema, &mut sr, collector);
                    self.charge(sr.work_cost());
                    res.merge_property_match(&mut sr, true);
                    res.merge_enum_values(&sr, self.schema.arena());
                    res.add_evaluated_property(name);
                }
            }
        }
    }

    /// `Draft2019Validator.applyUnevaluatedItems`.
    fn apply_unevaluated_items(&mut self, site: Site, res: &mut Res, collector: &mut Collector) {
        let kw = self.kw(site.schema);
        let Some(unevaluated) = kw.get("unevaluatedItems") else {
            return;
        };
        let items = self.array_items(site.node);
        if items.is_empty() {
            return;
        }
        let evaluated = res.evaluated_items_of(site.node);
        let remaining: Vec<usize> = (0..items.len())
            .filter(|i| !evaluated.contains(i))
            .collect();
        match unevaluated {
            Val::Bool(false) => {
                for idx in remaining {
                    let n = self.n(items[idx]);
                    let length = if n.length == TextSize::new(0) {
                        TextSize::new(1)
                    } else {
                        n.length
                    };
                    let m = kw.text("errorMessage").unwrap_or_else(|| {
                        l10n(
                            "Array has too many items according to schema. Expected {0} or fewer.",
                            &[&idx.to_string()],
                        )
                    });
                    let mut p = self.problem_at(site.schema, site.original, n.offset, length, m);
                    p.code = ERROR_CODE_PROPERTY_EXPECTED;
                    res.problems.push(p);
                    res.evaluated_items_of(site.node).insert(idx);
                }
            }
            Val::Bool(true) => res.evaluated_items_of(site.node).extend(remaining),
            other => {
                let Some(sub) = self.as_schema(other) else {
                    return;
                };
                for idx in remaining {
                    if self.limit_exceeded() {
                        break;
                    }
                    let mut sr = self.new_result();
                    self.validate_node(items[idx], sub, site.schema, &mut sr, collector);
                    self.charge(sr.work_cost());
                    res.merge_enum_values(&sr, self.schema.arena());
                    res.merge(sr);
                    res.evaluated_items_of(site.node).insert(idx);
                }
            }
        }
    }

    /// `Draft2020Validator.validateArrayNode`.
    fn validate_array_node_2020(&mut self, site: Site, res: &mut Res, collector: &mut Collector) {
        let kw = self.kw(site.schema);
        let items = self.array_items(site.node);
        res.evaluated_items_of(site.node);
        let prefix = match kw.get("prefixItems") {
            Some(Val::Arr(a)) => self.schema.items(*a),
            _ => &[],
        };
        for (i, (sub, item)) in prefix.iter().zip(items).enumerate() {
            if self.limit_exceeded() {
                break;
            }
            if let Some(sub) = self.as_schema(sub) {
                let mut ir = self.new_result();
                self.validate_node(*item, sub, site.schema, &mut ir, collector);
                self.charge(ir.work_cost());
                res.merge_property_match(&mut ir, false);
                res.merge_enum_values(&ir, self.schema.arena());
            }
            // evaluated even when invalid, so unevaluatedItems does not repeat the problem
            res.evaluated_items_of(site.node).insert(i);
        }
        let prefix_len = prefix.len();
        if !self.limit_exceeded() && items.len() > prefix_len {
            let rest = kw.get("items");
            if matches!(rest, Some(Val::Bool(false))) {
                let m = l10n(
                    "Array has too many items according to schema. Expected {0} or fewer.",
                    &[&prefix_len.to_string()],
                );
                res.problems.push(self.problem_on_node(site, m));
                res.evaluated_items_of(site.node)
                    .extend(prefix_len..items.len());
            } else if let Some(tail) = rest.and_then(|v| self.as_schema(v)) {
                for (i, item) in items.iter().enumerate().skip(prefix_len) {
                    if self.limit_exceeded() {
                        break;
                    }
                    let mut ir = self.new_result();
                    self.validate_node(*item, tail, site.schema, &mut ir, collector);
                    self.charge(ir.work_cost());
                    res.merge_property_match(&mut ir, false);
                    res.merge_enum_values(&ir, self.schema.arena());
                    res.evaluated_items_of(site.node).insert(i);
                }
            }
        }
        if self.limit_exceeded() {
            return;
        }
        let hooks = self.hooks;
        hooks.apply_contains(self, site, res);
        self.apply_array_length(site, res);
        self.apply_unique_items(site, res);
    }
}

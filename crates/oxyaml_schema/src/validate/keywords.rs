//! The string, number and array keywords of `baseValidator.js`.

use oxyaml_syntax::{AstId, AstKind, JsString, number_to_string};

use super::format;
use super::problem::l10n;
use super::uri;
use super::value::{float_safe_remainder, has_duplicates};
use super::{Collector, Ctx, Res, Site};
use crate::Val;

fn js_len(s: &JsString) -> usize {
    match s {
        JsString::Valid(s) => s.encode_utf16().count(),
        JsString::Lone(u) => u.len(),
    }
}

impl<'a> Ctx<'_, 'a> {
    fn limit_problem(&self, site: Site, res: &mut Res, template: &str, n: f64) {
        let m = l10n(template, &[&number_to_string(n)]);
        res.problems.push(self.problem_on_node(site, m));
    }

    /// yls `validateStringNode`.
    pub fn validate_string_node(&mut self, site: Site, res: &mut Res) {
        let AstKind::String(value) = &self.n(site.node).kind else {
            return;
        };
        let kw = self.kw(site.schema);
        if let Some(min) = kw.num("minLength")
            && (js_len(value) as f64) < min
        {
            self.limit_problem(
                site,
                res,
                "String is shorter than the minimum length of {0}.",
                min,
            );
        }
        if let Some(max) = kw.num("maxLength")
            && (js_len(value) as f64) > max
        {
            self.limit_problem(
                site,
                res,
                "String is longer than the maximum length of {0}.",
                max,
            );
        }
        let text = value.to_lossy();
        if let Some(pattern) = kw.string("pattern") {
            match self.regex_match(pattern, &text) {
                None => {
                    let m = l10n("Invalid pattern: \"{0}\"", &[pattern]);
                    res.problems.push(self.problem_on_node(site, m));
                }
                Some(false) => {
                    let m = kw
                        .text("patternErrorMessage")
                        .or_else(|| kw.text("errorMessage"))
                        .unwrap_or_else(|| {
                            l10n("String does not match the pattern of \"{0}\".", &[pattern])
                        });
                    res.problems.push(self.problem_on_node(site, m));
                }
                Some(true) => {}
            }
        }
        let Some(format_name) = kw.string("format") else {
            return;
        };
        match format_name {
            "uri" | "uri-reference" => {
                let error = if text.is_empty() {
                    Some("URI expected.")
                } else {
                    uri::parse_error(&text)
                };
                if let Some(error) = error {
                    let m = kw
                        .text("patternErrorMessage")
                        .or_else(|| kw.text("errorMessage"))
                        .unwrap_or_else(|| l10n("String is not a URI: {0}", &[error]));
                    res.problems.push(self.problem_on_node(site, m));
                }
            }
            other => {
                if let Some(f) = format::lookup(other)
                    && (text.is_empty() || !f.is_match(&text))
                {
                    let m = kw
                        .text("patternErrorMessage")
                        .or_else(|| kw.text("errorMessage"))
                        .unwrap_or_else(|| f.error_message.to_owned());
                    res.problems.push(self.problem_on_node(site, m));
                }
            }
        }
    }

    /// yls `validateNumberNode`.
    pub fn validate_number_node(&mut self, site: Site, res: &mut Res) {
        let AstKind::Number { value, .. } = &self.n(site.node).kind else {
            return;
        };
        let val = *value;
        let kw = self.kw(site.schema);
        if let Some(step) = kw.num("multipleOf")
            && float_safe_remainder(val, step) != 0.0
        {
            self.limit_problem(site, res, "Value is not divisible by {0}.", step);
        }
        let limits = self.hooks.number_limits(&kw);
        if let Some(l) = limits.exclusive_minimum
            && val <= l
        {
            self.limit_problem(site, res, "Value is below the exclusive minimum of {0}.", l);
        }
        if let Some(l) = limits.exclusive_maximum
            && val >= l
        {
            self.limit_problem(site, res, "Value is above the exclusive maximum of {0}.", l);
        }
        if let Some(l) = limits.minimum
            && val < l
        {
            self.limit_problem(site, res, "Value is below the minimum of {0}.", l);
        }
        if let Some(l) = limits.maximum
            && val > l
        {
            self.limit_problem(site, res, "Value is above the maximum of {0}.", l);
        }
    }

    pub fn array_items(&self, node: AstId) -> &'a [AstId] {
        match &self.n(node).kind {
            AstKind::Array { items } => items,
            _ => &[],
        }
    }

    /// yls `BaseValidator.validateArrayNode` (draft-07 tuple arrays: `items: []` and `additionalItems`).
    pub fn base_validate_array_node(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        let Site { node, schema, .. } = site;
        let kw = self.kw(schema);
        let items = self.array_items(node);
        let track = self.tracks_evaluated();
        match kw.get("items") {
            Some(Val::Arr(tuple)) => {
                let subs = self.schema.items(*tuple);
                for (index, sub) in subs.iter().enumerate() {
                    if self.limit_exceeded() {
                        break;
                    }
                    let sub_schema = self.as_schema(sub);
                    if let Some(item) = items.get(index).copied() {
                        let mut ir = self.new_result();
                        if let Some(s) = sub_schema {
                            self.validate_node(item, s, schema, &mut ir, collector);
                        }
                        self.charge(ir.work_cost());
                        res.merge_property_match(&mut ir, false);
                        res.merge_enum_values(&ir, self.schema.arena());
                        if track {
                            res.evaluated_items_of(node).insert(index);
                        }
                    } else if items.len() >= subs.len() {
                        res.properties_value_matches =
                            res.properties_value_matches.saturating_add(1);
                    }
                }
                if !self.limit_exceeded() && items.len() > subs.len() {
                    match kw.get("additionalItems") {
                        Some(Val::Bool(false)) => {
                            let m = l10n(
                                "Array has too many items according to schema. Expected {0} or fewer.",
                                &[&subs.len().to_string()],
                            );
                            res.problems.push(self.problem_on_node(site, m));
                            if track {
                                res.evaluated_items_of(node).extend(subs.len()..items.len());
                            }
                        }
                        Some(additional @ (Val::Obj(_) | Val::Null | Val::Arr(_))) => {
                            for (i, item) in items.iter().enumerate().skip(subs.len()) {
                                if self.limit_exceeded() {
                                    break;
                                }
                                let mut ir = self.new_result();
                                if let Some(s) = self.raw_schema(additional) {
                                    self.validate_node(*item, s, schema, &mut ir, collector);
                                }
                                self.charge(ir.work_cost());
                                res.merge_property_match(&mut ir, false);
                                res.merge_enum_values(&ir, self.schema.arena());
                                if track {
                                    res.evaluated_items_of(node).insert(i);
                                }
                            }
                        }
                        Some(Val::Bool(true)) if track => {
                            res.evaluated_items_of(node).extend(subs.len()..items.len());
                        }
                        _ => {}
                    }
                }
            }
            Some(other) => {
                if let Some(item_schema) = self.as_schema(other) {
                    for (i, item) in items.iter().enumerate() {
                        if self.limit_exceeded() {
                            break;
                        }
                        let mut ir = self.new_result();
                        self.validate_node(*item, item_schema, schema, &mut ir, collector);
                        self.charge(ir.work_cost());
                        res.merge_property_match(&mut ir, false);
                        res.merge_enum_values(&ir, self.schema.arena());
                        if track {
                            res.evaluated_items_of(node).insert(i);
                        }
                    }
                }
            }
            None => {}
        }
        if self.limit_exceeded() {
            return;
        }
        let hooks = self.hooks;
        hooks.apply_contains(self, site, res);
        self.apply_array_length(site, res);
        self.apply_unique_items(site, res);
    }

    /// yls `BaseValidator.applyContains`.
    pub fn base_apply_contains(&mut self, site: Site, res: &mut Res) {
        let kw = self.kw(site.schema);
        let Some(contains) = kw.get("contains") else {
            return;
        };
        let Some(sub) = self.as_schema(contains) else {
            return;
        };
        let items = self.array_items(site.node);
        let mut found = false;
        self.enter_combinator();
        for item in items {
            if self.limit_exceeded() {
                break;
            }
            let mut ir = self.new_result();
            self.validate_node(*item, sub, site.schema, &mut ir, &mut Collector::NoOp);
            if !ir.has_problems() {
                found = true;
                break;
            }
        }
        self.leave_combinator();
        if !self.limit_exceeded() && !found {
            let m = kw
                .text("errorMessage")
                .unwrap_or_else(|| "Array does not contain required item.".to_owned());
            res.problems.push(self.problem_on_node(site, m));
        }
    }

    pub fn apply_array_length(&mut self, site: Site, res: &mut Res) {
        let kw = self.kw(site.schema);
        let len = self.array_items(site.node).len() as f64;
        if let Some(min) = kw.num("minItems")
            && len < min
        {
            self.limit_problem(
                site,
                res,
                "Array has too few items. Expected {0} or more.",
                min,
            );
        }
        if let Some(max) = kw.num("maxItems")
            && len > max
        {
            self.limit_problem(
                site,
                res,
                "Array has too many items. Expected {0} or fewer.",
                max,
            );
        }
    }

    pub fn apply_unique_items(&mut self, site: Site, res: &mut Res) {
        if !matches!(
            self.kw(site.schema).get("uniqueItems"),
            Some(Val::Bool(true))
        ) {
            return;
        }
        let items = self.array_items(site.node);
        let mut values = Vec::with_capacity(items.len().min(64));
        for i in items {
            if self.limit_exceeded() {
                return;
            }
            values.push(self.node_value(*i, 1));
        }
        if has_duplicates(&values) {
            let m = "Array has duplicate items.".to_owned();
            res.problems.push(self.problem_on_node(site, m));
        }
    }
}

//! `validateGenericNode`: the keywords every node type shares (type, allOf, not, anyOf, oneOf, if/then/else,
//! enum, const, deprecationMessage) and the oneOf/anyOf best match.

use std::cmp::Ordering;

use oxyaml_syntax::{AstId, AstKind, AstNode, JsString, TextSize};

use super::problem::{
    ERROR_CODE_ENUM_VALUE_MISMATCH, ProblemData, ProblemType, l10n, warning_message,
};
use super::value::{JVal, json_stringify_val, val_to_json};
use super::{Collector, Ctx, Res, Sch, Site};
use crate::Val;

fn node_type(n: &AstNode) -> &'static str {
    n.custom_tag_return_type
        .map_or_else(|| n.type_name(), |c| c.as_str())
}

/// yls `matchesSchemaType`.
fn matches_schema_type(n: &AstNode, schema_type: &str) -> bool {
    let t = node_type(n);
    match schema_type {
        "integer" => {
            t == "integer"
                || (t == "number"
                    && matches!(
                        n.kind,
                        AstKind::Number {
                            is_integer: true,
                            ..
                        }
                    ))
        }
        "number" => t == "number" || t == "integer",
        other => t == other,
    }
}

/// yls `getSchemaRefTypeTitle`.
fn ref_type_title(r: &str) -> String {
    let after = r.rsplit_once('/').map_or(r, |(_, tail)| tail);
    let name = after.strip_suffix(".schema.json").unwrap_or(after);
    if name.is_empty() {
        "typeNotFound".to_owned()
    } else {
        name.to_owned()
    }
}

/// `new FilePatternAssociation(pattern)`: `convertSimple2RegExpPattern(pattern) + '$'`.
fn file_pattern_regex(pattern: &str) -> String {
    let mut source = String::new();
    for c in pattern.chars() {
        match c {
            '*' => source.push_str(".*"),
            '-' | '\\' | '{' | '}' | '+' | '?' | '|' | '^' | '$' | '.' | ',' | '[' | ']' | '('
            | ')' | '#' => {
                source.push('\\');
                source.push(c);
            }
            c if oxyaml_syntax::is_js_space(c) => {
                source.push('\\');
                source.push(c);
            }
            c => source.push(c),
        }
    }
    source.push('$');
    source
}

impl Ctx<'_, '_> {
    /// yls `getSchemaTypeName(schema, true)` for a schema whose `type` is `object`.
    fn object_type_name(&self, schema: Sch) -> String {
        let kw = self.kw(schema);
        if let Some(t) = kw.text("title") {
            return t;
        }
        if let Some(id) = kw
            .string("$id")
            .filter(|s| !s.is_empty() && s.contains('#'))
        {
            return ref_type_title(id);
        }
        let r = kw.truthy("$ref").or_else(|| kw.truthy("_$ref"));
        if let Some(Val::Str(s)) = r
            && s.contains('#')
        {
            return ref_type_title(s);
        }
        match self.closest_title(schema) {
            Some(t) if !t.is_empty() => format!("object({t})"),
            _ => "object".to_owned(),
        }
    }

    /// yls `isAutoCompleteEqualMaybe`.
    fn is_auto_complete_equal_maybe(
        &self,
        node: AstId,
        node_value: &JVal,
        schema_value: &Val,
    ) -> bool {
        if !self.call_from_auto_complete {
            return false;
        }
        if matches!(node_value, JVal::Null) && self.n(node).length == TextSize::new(0) {
            return true;
        }
        matches!(
            (node_value, schema_value),
            (JVal::Str(JsString::Valid(nv)), Val::Str(sv)) if sv.starts_with(nv.as_str())
        )
    }

    /// yls `validateGenericNode`.
    pub fn validate_generic_node(&mut self, site: Site, res: &mut Res, collector: &mut Collector) {
        let Site {
            node,
            schema,
            original,
        } = site;
        let kw = self.kw(schema);
        let n = self.n(node);

        match kw.get("type") {
            Some(Val::Arr(types)) => {
                let types = self.schema.items(*types);
                let any = types
                    .iter()
                    .any(|t| matches!(t, Val::Str(s) if matches_schema_type(n, s)));
                if !any {
                    let joined = types
                        .iter()
                        .map(|t| self.js_string(t))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let m = kw.text("errorMessage").unwrap_or_else(|| {
                        l10n("Incorrect type. Expected one of {0}.", &[&joined])
                    });
                    res.problems.push(self.problem_on_node(site, m));
                }
            }
            Some(t) if t.truthy() && !matches!(t, Val::Str(s) if matches_schema_type(n, s)) => {
                let schema_type = match t {
                    Val::Str(s) if &**s == "object" => self.object_type_name(schema),
                    other => self
                        .bad_type_text(schema)
                        .map_or_else(|| self.js_string(other), |t| t.to_string()),
                };
                let custom = kw.text("errorMessage");
                let custom_message = custom.is_some();
                let m = custom.unwrap_or_else(|| {
                    warning_message(
                        ProblemType::TypeMismatch,
                        std::slice::from_ref(&schema_type),
                    )
                });
                let mut p = self.problem_on_node(site, m);
                p.kind = Some(ProblemType::TypeMismatch);
                p.args = vec![schema_type];
                p.custom_message = custom_message;
                res.problems.push(p);
            }
            _ => {}
        }

        if let Some(Val::Arr(all_of)) = kw.get("allOf") {
            self.enter_combinator();
            for sub in self.schema.items(*all_of) {
                if self.limit_exceeded() {
                    break;
                }
                let Some(sub) = self.as_schema(sub) else {
                    continue;
                };
                let mut sr = self.new_result();
                let mut sc = collector.new_sub();
                self.validate_node(node, sub, schema, &mut sr, &mut sc);
                self.charge(sr.work_cost());
                res.merge_with_counts(sr);
                collector.merge(sc);
            }
            self.leave_combinator();
        }

        if !self.limit_exceeded()
            && let Some(not) = kw.get("not")
            && let Some(sub) = self.as_schema(not)
        {
            self.enter_combinator();
            let mut sr = self.new_result();
            let mut sc = collector.new_sub();
            self.validate_node(node, sub, schema, &mut sr, &mut sc);
            self.leave_combinator();
            if !self.limit_exceeded() && !sr.has_problems() {
                let m = "Matches a schema that is not allowed.".to_owned();
                res.problems.push(self.problem_on_node(site, m));
            }
            collector.merge_inverted(sc);
        }

        if !self.limit_exceeded()
            && let Some(Val::Arr(a)) = kw.get("anyOf")
        {
            self.test_alternatives(site, res, collector, self.schema.items(*a), false);
        }
        if !self.limit_exceeded()
            && let Some(Val::Arr(a)) = kw.get("oneOf")
        {
            self.test_alternatives(site, res, collector, self.schema.items(*a), true);
        }

        if !self.limit_exceeded()
            && let Some(cond) = kw.get("if").and_then(|v| self.as_schema(v))
        {
            let then = kw.get("then").and_then(|v| self.as_schema(v));
            let otherwise = kw.get("else").and_then(|v| self.as_schema(v));
            self.enter_combinator();
            let mut cr = self.new_result();
            let mut cc = collector.new_sub();
            self.validate_node(node, cond, schema, &mut cr, &mut cc);
            if !self.call_from_auto_complete {
                collector.merge(cc);
            }
            if let Some(pattern) = self.kw(cond).text("filePatternAssociation") {
                let uri = self.doc_uri();
                if self.regex_match(&file_pattern_regex(&pattern), &uri) != Some(true) {
                    let m = l10n(
                        "filePatternAssociation '{0}' does not match with doc uri '{1}'",
                        &[&pattern, &uri],
                    );
                    cr.problems.push(self.problem_on_node(site, m));
                }
            }
            let branch = if cr.has_problems() {
                otherwise
            } else {
                self.charge(cr.work_cost());
                res.merge_evaluated(&cr);
                then
            };
            if !self.limit_exceeded()
                && let Some(b) = branch
            {
                let mut br = self.new_result();
                let mut bc = collector.new_sub();
                self.validate_node(node, b, schema, &mut br, &mut bc);
                self.charge(br.work_cost());
                res.merge_with_counts(br);
                collector.merge(bc);
            }
            self.leave_combinator();
        }

        if self.limit_exceeded() {
            return;
        }

        let arena = self.schema.arena();
        if let Some(Val::Arr(values)) = kw.get("enum") {
            let val = self.node_value(node, 0);
            let values = self.schema.items(*values);
            let mut matched = false;
            for e in values {
                if self.limit_exceeded() {
                    return;
                }
                if self.value_equals(&val, e) || self.is_auto_complete_equal_maybe(node, &val, e) {
                    matched = true;
                    break;
                }
            }
            res.enum_values = Some(values.to_vec());
            res.enum_value_match = matched;
            if !matched {
                self.charge(values.len() as u64);
                let list = values
                    .iter()
                    .map(|v| json_stringify_val(arena, v))
                    .collect::<Vec<_>>()
                    .join(", ");
                let m = kw
                    .text("errorMessage")
                    .unwrap_or_else(|| l10n("Value is not accepted. Valid values: {0}.", &[&list]));
                let mut p = self.problem_on_node(site, m);
                p.code = ERROR_CODE_ENUM_VALUE_MISMATCH;
                p.data =
                    ProblemData::Values(values.iter().map(|v| val_to_json(arena, v)).collect());
                res.problems.push(p);
            }
        }

        if let Some(c) = kw.get("const") {
            let val = self.node_value(node, 0);
            if self.limit_exceeded() {
                return;
            }
            if self.value_equals(&val, c) || self.is_auto_complete_equal_maybe(node, &val, c) {
                res.enum_value_match = true;
            } else {
                let text = json_stringify_val(arena, c);
                let custom = kw.text("errorMessage");
                let custom_message = custom.is_some();
                let m = custom.unwrap_or_else(|| {
                    warning_message(ProblemType::Const, std::slice::from_ref(&text))
                });
                let mut p = self.problem_on_node(site, m);
                p.code = ERROR_CODE_ENUM_VALUE_MISMATCH;
                p.kind = Some(ProblemType::Const);
                p.args = vec![text];
                p.custom_message = custom_message;
                p.data = ProblemData::Values(vec![val_to_json(arena, c)]);
                res.problems.push(p);
                res.enum_value_match = false;
            }
            res.enum_values = Some(vec![c.clone()]);
        }

        if let Some(message) = kw.text("deprecationMessage")
            && let Some(parent) = n.parent
        {
            let parent_node = self.n(parent);
            let p = self.problem_at(
                schema,
                original,
                parent_node.offset,
                parent_node.length,
                message,
            );
            res.problems.push(p);
        }
    }

    /// The `testAlternatives` closure of `validateGenericNode` (`anyOf` when `max_one_match` is false).
    fn test_alternatives(
        &mut self,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
        alternatives: &[Val],
        max_one_match: bool,
    ) {
        let Site { node, schema, .. } = site;
        let n = self.n(node);
        let is_kubernetes = self.options().is_kubernetes;
        let tracks_evaluated = self.tracks_evaluated();
        let mark = self.slot_mark();
        self.enter_combinator();
        let mut valid_eval = tracks_evaluated.then(|| self.new_result());
        let mut sub_matches = 0usize;
        let mut best: Option<(Res, Sch, Collector)> = None;
        for alt in alternatives {
            if self.limit_exceeded() {
                break;
            }
            let sub_schema = self.copy_schema(alt);
            let mut sr = self.new_result();
            let mut sc = collector.new_sub();
            self.validate_node(node, sub_schema, schema, &mut sr, &mut sc);
            if (!sr.has_problems() || self.call_from_auto_complete)
                && self.kw(sub_schema).truthy("format").is_none()
            {
                sub_matches += 1;
            }
            if !sr.has_problems()
                && let Some(ref mut acc) = valid_eval
            {
                let cost = sr.work_cost();
                acc.merge_evaluated(&sr);
                if cost > 0 {
                    self.charge(cost);
                }
            }
            let Some((best_res, best_schema, best_col)) = best.as_mut() else {
                best = Some((sr, sub_schema, sc));
                continue;
            };
            if is_kubernetes {
                match sr.compare_kubernetes(best_res) {
                    Ordering::Greater => best = Some((sr, sub_schema, sc)),
                    Ordering::Equal => {
                        best_col.merge(sc);
                        best_res.merge_enum_values(&sr, self.schema.arena());
                    }
                    Ordering::Less => {}
                }
                continue;
            }
            if !max_one_match && !sr.has_problems() && !best_res.has_problems() {
                best_col.merge(sc);
                best_res.properties_matches = best_res
                    .properties_matches
                    .saturating_add(sr.properties_matches);
                best_res.properties_value_matches = best_res
                    .properties_value_matches
                    .saturating_add(sr.properties_value_matches);
                continue;
            }
            let compare = sr.compare_generic(best_res);
            let replace = compare == Ordering::Greater
                || (compare == Ordering::Equal
                    && max_one_match
                    && self.kw(*best_schema).string("type") == Some("object")
                    && !matches!(n.kind, AstKind::Null)
                    && node_type(n) != "object");
            if replace {
                best = Some((sr, sub_schema, sc));
            } else if compare == Ordering::Equal
                || (matches!(n.kind, AstKind::Null) && n.length == oxyaml_syntax::TextSize::new(0))
            {
                let merge_cost =
                    (best_res.problems.len() as u64).saturating_mul(sr.problems.len() as u64);
                best_col.merge(sc);
                best_res.merge_enum_values(&sr, self.schema.arena());
                best_res.merge_warning_generic(
                    &sr,
                    &[
                        ProblemType::MissingRequiredProp,
                        ProblemType::TypeMismatch,
                        ProblemType::Const,
                    ],
                );
                if merge_cost > 0 {
                    self.charge(merge_cost);
                }
            }
        }
        self.leave_combinator();
        if sub_matches > 1 && max_one_match {
            let one = oxyaml_syntax::TextSize::new(1);
            let p = self.problem_at(
                schema,
                site.original,
                n.offset,
                one,
                "Matches multiple schemas when only one must validate.".to_owned(),
            );
            res.problems.push(p);
        }
        if let Some((mut best_res, _, best_col)) = best {
            let cost = best_res.work_cost();
            res.merge_evaluated(&best_res);
            res.problems.append(&mut best_res.problems);
            res.properties_matches = res
                .properties_matches
                .saturating_add(best_res.properties_matches);
            res.properties_value_matches = res
                .properties_value_matches
                .saturating_add(best_res.properties_value_matches);
            res.enum_value_match = res.enum_value_match || best_res.enum_value_match;
            if let Some(values) = best_res.enum_values.as_ref() {
                res.extend_enum_values(values);
            }
            collector.merge(best_col);
            if cost > 0 {
                self.charge(cost);
            }
        }
        if let Some(acc) = valid_eval {
            res.merge_evaluated(&acc);
        }
        self.slot_release(mark);
    }
}

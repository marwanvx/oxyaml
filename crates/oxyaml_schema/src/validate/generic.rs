//! `validateGenericNode`: the keywords every node type shares (type, allOf, not, anyOf, oneOf, if/then/else,
//! enum, const, deprecationMessage) and the oneOf/anyOf best match.

use std::cmp::Ordering;

use oxyaml_syntax::{AstKind, AstNode};

use super::problem::{
    ERROR_CODE_ENUM_VALUE_MISMATCH, ProblemData, ProblemType, l10n, warning_message,
};
use super::value::{equals, json_stringify_val, node_value, val_to_json};
use super::{Ctx, Res, Sch, Site};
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

struct Alternative {
    result: Res,
}

fn pair(v: &mut [Alternative], target: usize, other: usize) -> (&mut Res, &Res) {
    if target < other {
        let (l, r) = v.split_at_mut(other);
        (&mut l[target].result, &r[0].result)
    } else {
        let (l, r) = v.split_at_mut(target);
        (&mut r[0].result, &l[other].result)
    }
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

    /// yls `validateGenericNode`.
    pub fn validate_generic_node(&mut self, site: Site, res: &mut Res) {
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
                let m = kw.text("errorMessage").unwrap_or_else(|| {
                    warning_message(
                        ProblemType::TypeMismatch,
                        std::slice::from_ref(&schema_type),
                    )
                });
                let mut p = self.problem_on_node(site, m);
                p.kind = Some(ProblemType::TypeMismatch);
                p.args = vec![schema_type];
                res.problems.push(p);
            }
            _ => {}
        }

        if let Some(Val::Arr(all_of)) = kw.get("allOf") {
            for sub in self.schema.items(*all_of) {
                let Some(sub) = self.as_schema(sub) else {
                    continue;
                };
                let mut sr = self.new_result();
                self.validate_node(node, sub, schema, &mut sr);
                res.merge_with_counts(sr);
            }
        }

        if let Some(not) = kw.get("not")
            && let Some(sub) = self.as_schema(not)
        {
            let mut sr = self.new_result();
            self.validate_node(node, sub, schema, &mut sr);
            if !sr.has_problems() {
                let m = "Matches a schema that is not allowed.".to_owned();
                res.problems.push(self.problem_on_node(site, m));
            }
        }

        if let Some(Val::Arr(a)) = kw.get("anyOf") {
            self.test_alternatives(site, res, self.schema.items(*a), false);
        }
        if let Some(Val::Arr(a)) = kw.get("oneOf") {
            self.test_alternatives(site, res, self.schema.items(*a), true);
        }

        if let Some(cond) = kw.get("if").and_then(|v| self.as_schema(v)) {
            let then = kw.get("then").and_then(|v| self.as_schema(v));
            let otherwise = kw.get("else").and_then(|v| self.as_schema(v));
            let mut cr = self.new_result();
            self.validate_node(node, cond, schema, &mut cr);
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
                res.merge_evaluated(&cr);
                then
            };
            if let Some(b) = branch {
                let mut br = self.new_result();
                self.validate_node(node, b, schema, &mut br);
                res.merge_with_counts(br);
            }
        }

        let arena = self.schema.arena();
        if let Some(Val::Arr(values)) = kw.get("enum") {
            let val = node_value(self.ast, node, 0);
            let values = self.schema.items(*values);
            let matched = values.iter().any(|e| equals(&val, e, arena, 0));
            res.enum_values = Some(values.to_vec());
            res.enum_value_match = matched;
            if !matched {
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
                    ProblemData::Values(values.iter().map(|v| val_to_json(arena, v, 0)).collect());
                res.problems.push(p);
            }
        }

        if let Some(c) = kw.get("const") {
            let val = node_value(self.ast, node, 0);
            if equals(&val, c, arena, 0) {
                res.enum_value_match = true;
            } else {
                let text = json_stringify_val(arena, c);
                let m = kw.text("errorMessage").unwrap_or_else(|| {
                    warning_message(ProblemType::Const, std::slice::from_ref(&text))
                });
                let mut p = self.problem_on_node(site, m);
                p.code = ERROR_CODE_ENUM_VALUE_MISMATCH;
                p.kind = Some(ProblemType::Const);
                p.args = vec![text];
                p.data = ProblemData::Values(vec![val_to_json(arena, c, 0)]);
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
        alternatives: &[Val],
        max_one_match: bool,
    ) {
        let Site { node, schema, .. } = site;
        let n = self.n(node);
        let is_kubernetes = self.options().is_kubernetes;
        let mark = self.slot_mark();
        let mut results: Vec<Alternative> = Vec::with_capacity(alternatives.len());
        let mut valid: Vec<usize> = Vec::new();
        let mut sub_matches = 0usize;
        let mut best: Option<(usize, Sch)> = None;
        for alt in alternatives {
            let sub_schema = self.copy_schema(alt);
            let mut sr = self.new_result();
            self.validate_node(node, sub_schema, schema, &mut sr);
            let idx = results.len();
            if !sr.has_problems() {
                if self.kw(sub_schema).truthy("format").is_none() {
                    sub_matches += 1;
                }
                valid.push(idx);
            }
            results.push(Alternative { result: sr });
            let Some((b, best_schema)) = best else {
                best = Some((idx, sub_schema));
                continue;
            };
            let (best_res, sub_res) = pair(&mut results, b, idx);
            if is_kubernetes {
                match sub_res.compare_kubernetes(best_res) {
                    Ordering::Greater => best = Some((idx, sub_schema)),
                    Ordering::Equal => best_res.merge_enum_values(sub_res, self.schema.arena()),
                    Ordering::Less => {}
                }
                continue;
            }
            if !max_one_match && !sub_res.has_problems() && !best_res.has_problems() {
                best_res.properties_matches += sub_res.properties_matches;
                best_res.properties_value_matches += sub_res.properties_value_matches;
                continue;
            }
            let compare = sub_res.compare_generic(best_res);
            let replace = compare == Ordering::Greater
                || (compare == Ordering::Equal
                    && max_one_match
                    && self.kw(best_schema).string("type") == Some("object")
                    && !matches!(n.kind, AstKind::Null)
                    && node_type(n) != "object");
            if replace {
                best = Some((idx, sub_schema));
            } else if compare == Ordering::Equal
                || (matches!(n.kind, AstKind::Null) && n.length == oxyaml_syntax::TextSize::new(0))
            {
                best_res.merge_enum_values(sub_res, self.schema.arena());
                best_res.merge_warning_generic(
                    sub_res,
                    &[
                        ProblemType::MissingRequiredProp,
                        ProblemType::TypeMismatch,
                        ProblemType::Const,
                    ],
                );
            }
        }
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
        if let Some((b, _)) = best {
            let best_res = &mut results[b].result;
            res.merge_evaluated(best_res);
            res.problems.append(&mut best_res.problems);
            res.properties_matches += best_res.properties_matches;
            res.properties_value_matches += best_res.properties_value_matches;
            res.enum_value_match = res.enum_value_match || best_res.enum_value_match;
            if let Some(values) = best_res.enum_values.as_ref().filter(|v| !v.is_empty()) {
                res.enum_values
                    .get_or_insert_with(Vec::new)
                    .extend(values.iter().cloned());
            }
        }
        if self.tracks_evaluated() {
            for i in valid {
                res.merge_evaluated(&results[i].result);
            }
        }
        self.slot_release(mark);
    }
}

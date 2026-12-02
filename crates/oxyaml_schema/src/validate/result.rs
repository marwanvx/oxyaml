//! yls `ValidationResult`: the problems of one (sub)validation plus the counters oneOf/anyOf best-match ranks by.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use oxyaml_syntax::AstId;

use super::problem::{ERROR_CODE_ENUM_VALUE_MISMATCH, Problem, ProblemType, l10n, warning_message};
use super::value::json_stringify_val;
use crate::{Arena, Val};

const YAML_SCHEMA_PREFIX: &str = "yaml-schema: ";

#[derive(Default, Debug)]
pub(crate) struct ValidationResult {
    pub problems: Vec<Problem>,
    pub properties_matches: usize,
    pub properties_value_matches: usize,
    pub primary_value_matches: usize,
    pub enum_value_match: bool,
    /// `null` in yls unless Kubernetes (then `[]`).
    pub enum_values: Option<Vec<Val>>,
    pub evaluated_properties: Option<HashSet<String>>,
    pub evaluated_items: Option<HashMap<AstId, HashSet<usize>>>,
}

impl ValidationResult {
    pub fn new(is_kubernetes: bool) -> Self {
        ValidationResult {
            enum_values: is_kubernetes.then(Vec::new),
            ..Default::default()
        }
    }

    pub fn has_problems(&self) -> bool {
        !self.problems.is_empty()
    }

    pub fn add_evaluated_property(&mut self, name: &str) {
        self.evaluated_properties
            .get_or_insert_with(HashSet::new)
            .insert(name.to_owned());
    }

    /// `getEvaluatedItems(node)`.
    pub fn evaluated_items_of(&mut self, node: AstId) -> &mut HashSet<usize> {
        self.evaluated_items
            .get_or_insert_with(HashMap::new)
            .entry(node)
            .or_default()
    }

    /// The evaluated-sets half of `merge` (also yls's `mergeEvaluated`).
    pub fn merge_evaluated(&mut self, other: &ValidationResult) {
        if let Some(props) = &other.evaluated_properties {
            self.evaluated_properties
                .get_or_insert_with(HashSet::new)
                .extend(props.iter().cloned());
        }
        if let Some(items) = &other.evaluated_items {
            let target = self.evaluated_items.get_or_insert_with(HashMap::new);
            for (node, set) in items {
                target.entry(*node).or_default().extend(set.iter().copied());
            }
        }
    }

    /// `merge(other)`.
    pub fn merge(&mut self, mut other: ValidationResult) {
        self.merge_evaluated(&other);
        self.problems.append(&mut other.problems);
    }

    /// `merge(sub)` followed by adding `sub`'s two match counters.
    pub fn merge_with_counts(&mut self, sub: ValidationResult) {
        self.properties_matches += sub.properties_matches;
        self.properties_value_matches += sub.properties_value_matches;
        self.merge(sub);
    }

    /// `mergePropertyMatch(result, mergeEvaluated)`.
    pub fn merge_property_match(&mut self, p: &mut ValidationResult, merge_evaluated: bool) {
        if merge_evaluated {
            self.merge_evaluated(p);
        }
        let clean = !p.has_problems();
        self.problems.append(&mut p.problems);
        self.properties_matches += 1;
        if p.enum_value_match || (clean && p.properties_matches > 0) {
            self.properties_value_matches += 1;
        }
        if p.enum_value_match && p.enum_values.is_some() {
            self.primary_value_matches += 1;
        }
    }

    /// `mergeEnumValues(other)`: also rewrites the message of every enum/const problem.
    pub fn merge_enum_values(&mut self, other: &ValidationResult, arena: &Arena) {
        if self.enum_value_match || other.enum_value_match {
            return;
        }
        let (Some(mine), Some(theirs)) = (self.enum_values.as_mut(), other.enum_values.as_ref())
        else {
            return;
        };
        mine.extend(theirs.iter().cloned());
        if !self
            .problems
            .iter()
            .any(|p| p.code == ERROR_CODE_ENUM_VALUE_MISMATCH)
        {
            return;
        }
        let mut unique: Vec<&Val> = Vec::new();
        for v in mine.iter() {
            if !unique.iter().any(|u| same_value_zero(u, v)) {
                unique.push(v);
            }
        }
        let list = unique
            .iter()
            .map(|v| json_stringify_val(arena, v))
            .collect::<Vec<_>>()
            .join(", ");
        let message = l10n("Value is not accepted. Valid values: {0}.", &[&list]);
        for p in &mut self.problems {
            if p.code == ERROR_CODE_ENUM_VALUE_MISMATCH {
                p.message.clone_from(&message);
            }
        }
    }

    /// `mergeWarningGeneric(sub, problemTypesToMerge)`.
    pub fn merge_warning_generic(&mut self, sub: &ValidationResult, kinds: &[ProblemType]) {
        if self.problems.is_empty() {
            return;
        }
        for kind in kinds {
            let best_indices: Vec<usize> = self
                .problems
                .iter()
                .enumerate()
                .filter(|(_, p)| p.kind == Some(*kind))
                .map(|(i, _)| i)
                .collect();
            for i in best_indices {
                let best = &mut self.problems[i];
                let Some(found) = sub.problems.iter().find(|p| {
                    p.kind == Some(*kind)
                        && p.range.start() == best.range.start()
                        && (*kind != ProblemType::MissingRequiredProp || p.args == best.args)
                }) else {
                    continue;
                };
                if !found.args.is_empty() {
                    for a in &found.args {
                        if !best.args.contains(a) {
                            best.args.push(a.clone());
                        }
                    }
                    if let Some(k) = best.kind {
                        best.message = warning_message(k, &best.args);
                    }
                }
                merge_sources(found, best);
            }
        }
    }

    /// `compareGeneric`.
    pub fn compare_generic(&self, other: &ValidationResult) -> Ordering {
        let has = self.has_problems();
        if has != other.has_problems() {
            return if has {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if self.enum_value_match != other.enum_value_match {
            return if other.enum_value_match {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        self.properties_value_matches
            .cmp(&other.properties_value_matches)
            .then(self.primary_value_matches.cmp(&other.primary_value_matches))
            .then(self.properties_matches.cmp(&other.properties_matches))
    }

    /// `compareKubernetes`.
    pub fn compare_kubernetes(&self, other: &ValidationResult) -> Ordering {
        let has = self.has_problems();
        if self.properties_matches != other.properties_matches {
            return self.properties_matches.cmp(&other.properties_matches);
        }
        if self.enum_value_match != other.enum_value_match {
            return if other.enum_value_match {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if self.primary_value_matches != other.primary_value_matches {
            return self.primary_value_matches.cmp(&other.primary_value_matches);
        }
        if self.properties_value_matches != other.properties_value_matches {
            return self
                .properties_value_matches
                .cmp(&other.properties_value_matches);
        }
        if has != other.has_problems() {
            return if has {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        Ordering::Equal
    }
}

/// `mergeSources(mergingResult, bestResult)`.
fn merge_sources(merging: &Problem, best: &mut Problem) {
    let merging_source = merging
        .source
        .strip_prefix(YAML_SCHEMA_PREFIX)
        .unwrap_or(&merging.source);
    if !merging_source.is_empty()
        && !best.source.is_empty()
        && !best.source.contains(merging_source)
    {
        best.source.push_str(" | ");
        best.source.push_str(merging_source);
    }
    if let Some(first) = merging.schema_uri.first()
        && !best.schema_uri.contains(first)
    {
        best.schema_uri.extend(merging.schema_uri.iter().cloned());
    }
}

/// JS `SameValueZero` as `new Set` uses it on enum values (objects and arrays by identity).
fn same_value_zero(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

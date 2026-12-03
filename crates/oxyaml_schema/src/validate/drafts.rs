//! The draft classes of yls (`draft04Validator.js`, `draft07Validator.js`) and `validatorFactory.js`.
//!
//! 2019-09 and 2020-12 (`draft2019Validator.js`, `draft2020Validator.js`) are in `draft2019.rs`. A draft is a unit
//! struct implementing [`DraftHooks`]: it overrides the methods its yls class overrides (the defaults are
//! `BaseValidator`'s) and [`hooks_for`] returns it.

use super::draft2019::{Draft2019, Draft2020};
use super::{Collector, Ctx, Kw, Res, Seen, Site};

/// yls `SchemaDraft` (the drafts a `$schema` can select).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SchemaDraft {
    V4,
    V7,
    V2019_09,
    V2020_12,
}

impl SchemaDraft {
    /// yls's numbers: 4, 7, 19, 20.
    #[must_use]
    pub fn number(self) -> u8 {
        match self {
            SchemaDraft::V4 => 4,
            SchemaDraft::V7 => 7,
            SchemaDraft::V2019_09 => 19,
            SchemaDraft::V2020_12 => 20,
        }
    }

    #[must_use]
    pub fn from_number(n: u8) -> Option<Self> {
        match n {
            4 => Some(SchemaDraft::V4),
            7 => Some(SchemaDraft::V7),
            19 => Some(SchemaDraft::V2019_09),
            20 => Some(SchemaDraft::V2020_12),
            _ => None,
        }
    }
}

/// `getNumberLimits(schema)`.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct NumberLimits {
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub exclusive_minimum: Option<f64>,
    pub exclusive_maximum: Option<f64>,
}

/// What differs between yls's validator classes.
pub(crate) trait DraftHooks: Sync {
    /// `getCurrentSchemaDraft()`.
    fn draft(&self) -> SchemaDraft;

    fn number_limits(&self, kw: &Kw<'_>) -> NumberLimits;

    /// Whether `evaluatedProperties`/`evaluatedItems` are tracked (only `unevaluated*` reads them).
    fn tracks_evaluated(&self) -> bool {
        false
    }

    /// Whether `validateNode` calls [`Self::apply_unevaluated_properties`] (yls collects the seen keys for it).
    fn collects_seen_keys(&self) -> bool {
        false
    }

    fn validate_array_node(
        &self,
        cx: &mut Ctx<'_, '_>,
        site: Site,
        res: &mut Res,
        collector: &mut Collector,
    ) {
        cx.base_validate_array_node(site, res, collector);
    }

    fn apply_contains(&self, cx: &mut Ctx<'_, '_>, site: Site, res: &mut Res) {
        cx.base_apply_contains(site, res);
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
    }

    fn apply_unevaluated_properties(
        &self,
        _cx: &mut Ctx<'_, '_>,
        _site: Site,
        _res: &mut Res,
        _collector: &mut Collector,
        _seen: &Seen,
    ) {
    }

    fn apply_unevaluated_items(
        &self,
        _cx: &mut Ctx<'_, '_>,
        _site: Site,
        _res: &mut Res,
        _collector: &mut Collector,
    ) {
    }
}

/// yls `Draft04Validator`: `exclusiveMinimum`/`exclusiveMaximum` are booleans on `minimum`/`maximum`.
struct Draft04;

impl DraftHooks for Draft04 {
    fn draft(&self) -> SchemaDraft {
        SchemaDraft::V4
    }

    fn number_limits(&self, kw: &Kw<'_>) -> NumberLimits {
        let minimum = kw.num("minimum");
        let maximum = kw.num("maximum");
        let flag = |key: &str| matches!(kw.get(key), Some(crate::Val::Bool(true)));
        let exclusive_minimum = if flag("exclusiveMinimum") {
            minimum
        } else {
            None
        };
        let exclusive_maximum = if flag("exclusiveMaximum") {
            maximum
        } else {
            None
        };
        NumberLimits {
            minimum: if exclusive_minimum.is_none() {
                minimum
            } else {
                None
            },
            maximum: if exclusive_maximum.is_none() {
                maximum
            } else {
                None
            },
            exclusive_minimum,
            exclusive_maximum,
        }
    }
}

/// yls `Draft07Validator`: `exclusiveMinimum`/`exclusiveMaximum` are numeric bounds.
struct Draft07;

impl DraftHooks for Draft07 {
    fn draft(&self) -> SchemaDraft {
        SchemaDraft::V7
    }

    fn number_limits(&self, kw: &Kw<'_>) -> NumberLimits {
        let exclusive_minimum = kw.num("exclusiveMinimum");
        let exclusive_maximum = kw.num("exclusiveMaximum");
        NumberLimits {
            minimum: if exclusive_minimum.is_none() {
                kw.num("minimum")
            } else {
                None
            },
            maximum: if exclusive_maximum.is_none() {
                kw.num("maximum")
            } else {
                None
            },
            exclusive_minimum,
            exclusive_maximum,
        }
    }
}

static DRAFT04: Draft04 = Draft04;
static DRAFT07: Draft07 = Draft07;
static DRAFT2019: Draft2019 = Draft2019;
static DRAFT2020: Draft2020 = Draft2020;

/// yls `getValidator(schemaDraft)`: draft-07 unless the schema selects another draft.
pub(crate) fn hooks_for(draft: Option<u8>) -> &'static dyn DraftHooks {
    match draft.and_then(SchemaDraft::from_number) {
        Some(SchemaDraft::V4) => &DRAFT04,
        Some(SchemaDraft::V2019_09) => &DRAFT2019,
        Some(SchemaDraft::V2020_12) => &DRAFT2020,
        _ => &DRAFT07,
    }
}

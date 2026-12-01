//! yls's `yaml.customTags` setting: `parseCustomTag` (`utils/customTags.js`) and the `CommonTagImpl` tags built from it
//! (`parser/custom-tag-provider.js`). The only place that parses the setting.

use crate::js::{is_js_space, trim};

/// What a custom tag applies to (`CommonTagImpl.type`): `scalar` (the default), `mapping` or `sequence`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CustomTagKind {
    Scalar,
    Mapping,
    Sequence,
}

/// The normalized `returnType` of `kind:returnType` (`customTagReturnTypeAliases`): what the ast-converter reads as
/// `customTagReturnType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CustomReturnType {
    Object,
    Array,
    String,
    Number,
    Integer,
    Boolean,
    Null,
}

impl CustomReturnType {
    /// The normalized name, as yls stores it on the node (`object`, `array`, `string`, ...).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            CustomReturnType::Object => "object",
            CustomReturnType::Array => "array",
            CustomReturnType::String => "string",
            CustomReturnType::Number => "number",
            CustomReturnType::Integer => "integer",
            CustomReturnType::Boolean => "boolean",
            CustomReturnType::Null => "null",
        }
    }
}

/// A tag from yls's `yaml.customTags` setting (`CommonTagImpl`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CustomTag {
    pub tag: String,
    pub kind: CustomTagKind,
    pub return_type: Option<CustomReturnType>,
}

impl CustomTag {
    /// `parseCustomTag(str)`: `"!Tag"`, `"!Tag kind"` or `"!Tag kind:returnType"` (whitespace-separated; the kind and
    /// the return type are case-insensitive; words after the second are ignored). `None` for what yls ignores:
    /// an empty string, an unknown kind or return type, or more than two `:`-separated parts.
    #[must_use]
    pub fn parse(setting: &str) -> Option<CustomTag> {
        let mut words = trim(setting).split(is_js_space).filter(|w| !w.is_empty());
        let tag = words.next()?;
        let raw = words
            .next()
            .map_or_else(|| "scalar".to_owned(), str::to_lowercase);
        let mut parts = raw.split(':');
        let kind = match parts.next() {
            Some("scalar") => CustomTagKind::Scalar,
            Some("mapping") => CustomTagKind::Mapping,
            Some("sequence") => CustomTagKind::Sequence,
            _ => return None,
        };
        let ret = parts.next();
        // `extra` is tested for truthiness: `scalar:string:` (empty third part) is valid
        if parts.next().is_some_and(|extra| !extra.is_empty()) {
            return None;
        }
        let return_type = match ret {
            Some("object" | "mapping") => Some(CustomReturnType::Object),
            Some("array" | "sequence") => Some(CustomReturnType::Array),
            Some("string" | "scalar") => Some(CustomReturnType::String),
            Some("number") => Some(CustomReturnType::Number),
            Some("integer") => Some(CustomReturnType::Integer),
            Some("boolean") => Some(CustomReturnType::Boolean),
            Some("null") => Some(CustomReturnType::Null),
            // The alias table is a plain JS object: `constructor` and `__proto__` find a truthy inherited property.
            // The tag is valid, but the stored return type is no string, so `getCustomTagReturnType` reads `undefined`.
            None | Some("constructor" | "__proto__") => None,
            Some(_) => return None,
        };
        Some(CustomTag {
            tag: tag.to_owned(),
            kind,
            return_type,
        })
    }

    /// `getCustomTags(customTags)` without the `!include` tag (the schema adds it): the valid tags of the setting, in order.
    #[must_use]
    pub fn from_settings<S: AsRef<str>>(settings: &[S]) -> Vec<CustomTag> {
        settings
            .iter()
            .filter_map(|s| CustomTag::parse(s.as_ref()))
            .collect()
    }
}

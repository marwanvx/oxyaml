//! Fuzz target: arbitrary bytes through JSON-Schema parsing, `$ref` resolution and YAML validation.
//!
//! Input layout:
//! - Byte 0 (option bitmask, 4 bits):
//!   - bit 0 (`0x01`): `ValidationOptions::is_kubernetes`
//!   - bit 1 (`0x02`): `ValidationOptions::disable_additional_properties`
//!   - bit 2 (`0x04`): YAML version (`0` = 1.2, `1` = 1.1)
//!   - bit 3 (`0x08`): register a second schema at `file:///fuzz/other.json` for `$ref` resolution
//! - Remainder, split on `0x00` bytes (each part decoded with `String::from_utf8_lossy`):
//!   - Part A (up to the first `0x00`, or all remaining bytes): root schema (`file:///fuzz/root.json`)
//!   - Part B (after the first `0x00`): YAML document text (empty if there is no `0x00`)
//!   - Part C (only when bit 3 is set, after the second `0x00`): second schema (`file:///fuzz/other.json`)
//!
//! Any panic, stack overflow or hang is a finding; resolution errors are normal outcomes.
#![no_main]

use std::collections::HashMap;

use libfuzzer_sys::fuzz_target;
use oxyaml_schema::{
    LoadError, SchemaId, SchemaLoader, ValidationOptions, resolve_schema, validate,
};
use oxyaml_syntax::{ParseOptions, Version, parse};

const ROOT_URI: &str = "file:///fuzz/root.json";
const OTHER_URI: &str = "file:///fuzz/other.json";

struct MemLoader {
    schemas: HashMap<String, String>,
}

impl SchemaLoader for MemLoader {
    fn load(&self, id: &SchemaId) -> Result<String, LoadError> {
        match self.schemas.get(id.as_str()) {
            Some(text) => Ok(text.clone()),
            None if id.as_str().starts_with("file:") => Ok(String::new()),
            None => Err(LoadError::new("no offline copy")),
        }
    }
}

fn split_nul(bytes: &[u8]) -> (&[u8], &[u8]) {
    match bytes.iter().position(|&b| b == 0) {
        Some(i) => (&bytes[..i], &bytes[i + 1..]),
        None => (bytes, &[]),
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };

    let has_other = selector & 8 != 0;
    let (schema_bytes, tail) = split_nul(rest);
    let (doc_bytes, other_bytes) = if has_other {
        let (doc, other) = split_nul(tail);
        (doc, Some(other))
    } else {
        (tail, None)
    };

    let root_id = SchemaId::new(ROOT_URI);
    let mut schemas = HashMap::with_capacity(if has_other { 2 } else { 1 });
    schemas.insert(
        root_id.as_str().to_owned(),
        String::from_utf8_lossy(schema_bytes).into_owned(),
    );
    if let Some(other) = other_bytes {
        let other_id = SchemaId::new(OTHER_URI);
        schemas.insert(
            other_id.as_str().to_owned(),
            String::from_utf8_lossy(other).into_owned(),
        );
    }

    let loader = MemLoader { schemas };
    let Ok(resolved) = resolve_schema(&loader, &root_id) else {
        return;
    };

    let version = if selector & 4 == 0 {
        Version::V1_2
    } else {
        Version::V1_1
    };
    let parse_options = ParseOptions::from_settings::<&str>(version, &[]);
    let doc_text = String::from_utf8_lossy(doc_bytes);
    let parsed = parse(&doc_text, &parse_options);

    let validation_options = ValidationOptions {
        is_kubernetes: selector & 1 != 0,
        disable_additional_properties: selector & 2 != 0,
    };
    for doc in &parsed.documents {
        let _ = validate(&resolved.schema, &doc.ast, validation_options);
    }
});

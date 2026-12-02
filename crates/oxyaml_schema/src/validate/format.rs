//! yls's `formats` table (`baseValidator.js`): the patterns are copied as JS source and compiled once.

use std::sync::OnceLock;

use super::regex::JsRegex;

pub(crate) struct Format {
    pub error_message: &'static str,
    regex: OnceLock<Option<JsRegex>>,
    pattern: &'static str,
    flags: &'static str,
}

impl Format {
    const fn new(error_message: &'static str, pattern: &'static str, flags: &'static str) -> Self {
        Format {
            error_message,
            regex: OnceLock::new(),
            pattern,
            flags,
        }
    }

    pub fn is_match(&self, value: &str) -> bool {
        self.regex
            .get_or_init(|| JsRegex::new(self.pattern, self.flags))
            .as_ref()
            .is_none_or(|r| r.is_match(value))
    }
}

static COLOR_HEX: Format = Format::new(
    "Invalid color format. Use #RGB, #RGBA, #RRGGBB or #RRGGBBAA.",
    r"^#([0-9A-Fa-f]{3,4}|([0-9A-Fa-f]{2}){3,4})$",
    "",
);
static DATE_TIME: Format = Format::new(
    "String is not a RFC3339 date-time.",
    r"^(\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):([0-5][0-9]):([0-5][0-9]|60)(\.[0-9]+)?(Z|(\+|-)([01][0-9]|2[0-3]):([0-5][0-9]))$",
    "i",
);
static DATE: Format = Format::new(
    "String is not a RFC3339 date.",
    r"^(\d{4})-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$",
    "i",
);
static TIME: Format = Format::new(
    "String is not a RFC3339 time.",
    r"^([01][0-9]|2[0-3]):([0-5][0-9]):([0-5][0-9]|60)(\.[0-9]+)?(Z|(\+|-)([01][0-9]|2[0-3]):([0-5][0-9]))$",
    "i",
);
static EMAIL: Format = Format::new(
    "String is not an e-mail address.",
    r#"^(([^<>()[\]\\.,;:\s@"]+(\.[^<>()[\]\\.,;:\s@"]+)*)|(".+"))@((\[[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}])|(([a-zA-Z\-0-9]+\.)+[a-zA-Z]{2,}))$"#,
    "",
);
static IPV4: Format = Format::new(
    "String does not match IPv4 format.",
    r"^((25[0-5]|(2[0-4]|1\d|[1-9]|)\d)\.?\b){4}$",
    "",
);
static IPV6: Format = Format::new(
    "String does not match IPv6 format.",
    r"^([0-9a-f]|:){1,4}(:([0-9a-f]{0,4})*){1,7}$",
    "i",
);

/// The table entry for a `format` name that is not `uri`/`uri-reference`.
pub(crate) fn lookup(name: &str) -> Option<&'static Format> {
    Some(match name {
        "color-hex" => &COLOR_HEX,
        "date-time" => &DATE_TIME,
        "date" => &DATE,
        "time" => &TIME,
        "email" => &EMAIL,
        "ipv4" => &IPV4,
        "ipv6" => &IPV6,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_patterns_compile_and_match() {
        for (name, good, bad) in [
            ("color-hex", "#fff", "fff"),
            ("date-time", "2024-01-02T03:04:05Z", "2024-01-02"),
            ("date", "2024-01-02", "2024-13-02"),
            ("time", "03:04:05Z", "3:4"),
            ("email", "a.b@example.com", "a@b"),
            ("ipv4", "192.168.0.1", "256.1.1.1"),
            ("ipv6", "::1", "zz"),
        ] {
            let f = lookup(name).expect("format");
            assert!(f.is_match(good), "{name} {good}");
            assert!(!f.is_match(bad), "{name} {bad}");
        }
    }
}

//! The schema a YAML document names itself: `getSchemaFromModeline` (`utils/modelineUtil.js`) and `getDollarSchema`
//! (`utils/dollarUtils.js`).

use oxyaml_syntax::{AstKind, JsValue, YamlDocument, is_js_space};

/// `getSchemaFromModeline`: the schema of the first `# yaml-language-server:` or `# $schema:` comment above the document.
#[must_use]
pub fn schema_from_modeline(header_comments: &[String]) -> Option<&str> {
    let line = header_comments.iter().find(|line| is_modeline(line))?;
    // /\$schema(?:=|:[^\S\r\n]*)(\S+)/: the first occurrence that is followed by a value
    let mut from = 0;
    while let Some(at) = line[from..].find("$schema") {
        let after = &line[from + at + "$schema".len()..];
        let value = if let Some(rest) = after.strip_prefix('=') {
            Some(rest)
        } else {
            after
                .strip_prefix(':')
                .map(|rest| rest.trim_start_matches(|c| is_js_space(c) && c != '\r' && c != '\n'))
        };
        if let Some(value) = value {
            let end = value.find(is_js_space).unwrap_or(value.len());
            if end > 0 {
                return Some(&value[..end]);
            }
        }
        from += at + "$schema".len();
    }
    None
}

/// `isModeline`: /^#\s+(?:yaml-language-server\s*:|\$schema:)/.
fn is_modeline(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('#') else {
        return false;
    };
    let rest_trimmed = rest.trim_start_matches(is_js_space);
    if rest_trimmed.len() == rest.len() {
        return false;
    }
    rest_trimmed.starts_with("$schema:")
        || rest_trimmed
            .strip_prefix("yaml-language-server")
            .is_some_and(|after| after.trim_start_matches(is_js_space).starts_with(':'))
}

/// `getDollarSchema`: the string value of the first `$schema` property of a mapping root.
#[must_use]
pub fn dollar_schema(document: &YamlDocument) -> Option<String> {
    let ast = &document.ast;
    let root = ast.node(ast.root()?);
    let AstKind::Object { properties } = &root.kind else {
        return None;
    };
    properties.iter().find_map(|id| {
        let AstKind::Property {
            key: Some(key),
            value: Some(value),
        } = ast.node(*id).kind
        else {
            return None;
        };
        match (
            ast.node(key).kind.js_value(),
            ast.node(value).kind.js_value(),
        ) {
            (Some(JsValue::String(name)), Some(JsValue::String(text))) if name == "$schema" => {
                Some(text)
            }
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modeline(lines: &[&str]) -> Option<String> {
        let lines: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
        schema_from_modeline(&lines).map(str::to_owned)
    }

    #[test]
    fn modeline_forms() {
        assert_eq!(
            modeline(&["# yaml-language-server: $schema=a.json"]).as_deref(),
            Some("a.json")
        );
        assert_eq!(
            modeline(&["#   yaml-language-server  :  $schema=a.json other"]).as_deref(),
            Some("a.json")
        );
        assert_eq!(modeline(&["# $schema: b.json"]).as_deref(), Some("b.json"));
        assert_eq!(
            modeline(&["# yaml-language-server: $schema:   c.json"]).as_deref(),
            Some("c.json")
        );
        // the first modeline decides, a later one is not tried
        assert_eq!(
            modeline(&[
                "# yaml-language-server: nothing",
                "# yaml-language-server: $schema=a.json"
            ]),
            None
        );
        assert_eq!(modeline(&["#yaml-language-server: $schema=a.json"]), None);
        assert_eq!(modeline(&["# comment $schema=a.json"]), None);
        // an occurrence without a value is skipped
        assert_eq!(
            modeline(&["# yaml-language-server: $schema= $schema=d.json"]).as_deref(),
            Some("d.json")
        );
    }
}

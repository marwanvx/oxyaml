//! The texts yls itself adds (the composer's come from `oxyaml_syntax`). English strings of its l10n bundle
//! (`l10n/bundle.l10n.json`); a client locale does not change them (yls loads a bundle only for a `l10nPath` it is
//! given).

/// `l10n.t('Unused anchor "{0}"', source)`
pub(super) fn unused_anchor(source: &str) -> String {
    format!("Unused anchor \"{source}\"")
}

/// `l10n.t('Unresolved alias "{0}"', node.toString())`
pub(super) fn unresolved_alias(source: &str) -> String {
    format!("Unresolved alias \"{source}\"")
}

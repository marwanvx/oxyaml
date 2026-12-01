//! Port of `getDocumentHeaderComments` of yls's `parser/yamlParser07.js`.

use crate::cst::{self, Ty};

/// The comments before each document of a stream: those at stream level since the previous document or `...`, then
/// the comments of the document's own start tokens. Anything else at stream level (an error token, a stray `---`)
/// drops the pending ones. Comments left over at the end form one more entry (upstream does the same, and
/// `parse()` pairs entries with documents by index).
pub(crate) fn document_header_comments(tokens: &[cst::Node<'_>]) -> Vec<Vec<String>> {
    let mut result: Vec<Vec<String>> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    for token in tokens {
        match token {
            cst::Node::Source(t) => match t.ty {
                Ty::Comment => pending.push(t.source.to_owned()),
                Ty::Newline | Ty::Space | Ty::ByteOrderMark => {}
                _ => pending.clear(),
            },
            cst::Node::Directive { .. } => {}
            cst::Node::Document(d) => {
                let mut comments = std::mem::take(&mut pending);
                comments.extend(
                    d.start
                        .iter()
                        .filter(|t| t.ty == Ty::Comment)
                        .map(|t| t.source.to_owned()),
                );
                result.push(comments);
            }
            _ => pending.clear(),
        }
    }
    if !pending.is_empty() {
        result.push(pending);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(src: &str) -> Vec<Vec<String>> {
        let bump = bumpalo::Bump::new();
        document_header_comments(&cst::parse(src, false, &bump).tokens)
    }

    #[test]
    fn comments_before_each_document() {
        let got = headers("# one\n# two\na: 1\n...\n# three\n---\n# four\nb: 2\n");
        assert_eq!(got[0], ["# one", "# two"]);
        assert_eq!(got[1], ["# three", "# four"]);
    }

    #[test]
    fn trailing_comments_after_a_document_end_form_an_extra_entry() {
        let got = headers("a: 1\n...\n# tail\n");
        assert_eq!(
            got.last().map(Vec::as_slice),
            Some(["# tail".to_owned()].as_slice())
        );
    }
}

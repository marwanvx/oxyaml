//! Port of `getDocumentHeaderComments` of yls's `parser/yamlParser07.js`.

use crate::cst::{self, Ty};

/// The comments before each document of a stream: those at stream level since the previous document or `...`, then
/// the comments of the document's own start tokens. Anything else at stream level (an error token, a stray `---`)
/// drops the pending ones. Comments left over at the end form one more entry (upstream does the same, and
/// `parse()` pairs entries with documents by index). Fed one top-level token at a time.
#[derive(Default)]
pub(crate) struct HeaderComments {
    result: Vec<Vec<String>>,
    pending: Vec<String>,
}

impl HeaderComments {
    pub(crate) fn push(&mut self, token: &cst::Node<'_>) {
        match token {
            cst::Node::Source(t) => match t.ty {
                Ty::Comment => self.pending.push(t.source.to_owned()),
                Ty::Newline | Ty::Space | Ty::ByteOrderMark => {}
                _ => self.pending.clear(),
            },
            cst::Node::Directive { .. } => {}
            cst::Node::Document(d) => {
                let mut comments = std::mem::take(&mut self.pending);
                comments.extend(
                    d.start
                        .iter()
                        .filter(|t| t.ty == Ty::Comment)
                        .map(|t| t.source.to_owned()),
                );
                self.result.push(comments);
            }
            _ => self.pending.clear(),
        }
    }

    pub(crate) fn finish(mut self) -> Vec<Vec<String>> {
        if !self.pending.is_empty() {
            self.result.push(self.pending);
        }
        self.result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(src: &str) -> Vec<Vec<String>> {
        {
        let mut h = HeaderComments::default();
        for t in &cst::parse(src, false).tokens {
            h.push(t);
        }
        h.finish()
    }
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

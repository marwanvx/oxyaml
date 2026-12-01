//! `KeyPath`: where a node sits inside its document.

use std::fmt;

/// One step of a [`KeyPath`].
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum PathSegment {
    /// A property of a mapping (the key's text; non-string scalar keys as JS's `String(v)`).
    Key(String),
    /// An item of a sequence.
    Index(usize),
}

/// The path of keys and indices from the root of a document to a node. Renders as a JSON Pointer (RFC 6901): the
/// root is the empty string, `~` is `~0` and `/` is `~1` inside a key. Equality compares segments, so the key `"0"` and
/// the index `0` differ although they render alike.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct KeyPath(Vec<PathSegment>);

impl KeyPath {
    #[must_use]
    pub fn root() -> Self {
        KeyPath(Vec::new())
    }

    #[must_use]
    pub fn from_segments(segments: Vec<PathSegment>) -> Self {
        KeyPath(segments)
    }

    #[must_use]
    pub fn segments(&self) -> &[PathSegment] {
        &self.0
    }

    #[must_use]
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// This path plus a key.
    #[must_use]
    pub fn key(&self, key: impl Into<String>) -> Self {
        let mut p = self.clone();
        p.0.push(PathSegment::Key(key.into()));
        p
    }

    /// This path plus an index.
    #[must_use]
    pub fn index(&self, index: usize) -> Self {
        let mut p = self.clone();
        p.0.push(PathSegment::Index(index));
        p
    }

    /// The path without its last segment; `None` for the root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.0.split_last()?;
        Some(KeyPath(rest.to_vec()))
    }

    /// Whether `prefix` is this path or one of its ancestors.
    #[must_use]
    pub fn starts_with(&self, prefix: &KeyPath) -> bool {
        self.0.starts_with(&prefix.0)
    }
}

impl fmt::Display for KeyPath {
    /// The JSON Pointer.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for seg in &self.0 {
            f.write_str("/")?;
            match seg {
                PathSegment::Index(i) => write!(f, "{i}")?,
                PathSegment::Key(k) => {
                    for c in k.chars() {
                        match c {
                            '~' => f.write_str("~0")?,
                            '/' => f.write_str("~1")?,
                            c => write!(f, "{c}")?,
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

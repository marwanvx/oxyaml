//! Cancellation tokens that background tasks poll.
//!
//! A token is cancelled in two ways: explicitly (`$/cancelRequest`, shutdown) or because it was
//! issued by a [`Generation`] that has since advanced. Document sync (task 5.4) keeps one
//! `Generation` per document and bumps it on every change, so diagnostics started for an older
//! version see their token cancelled without anyone tracking them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Clone)]
struct Issued {
    generation: Arc<AtomicU64>,
    value: u64,
}

/// A cheap, clonable flag a task polls with [`is_cancelled`](Self::is_cancelled).
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    requested: Arc<AtomicBool>,
    issued: Option<Issued>,
}

impl CancelToken {
    /// A token that is cancelled only by [`cancel`](Self::cancel).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancels this token and every clone of it.
    pub fn cancel(&self) {
        self.requested.store(true, Ordering::Release);
    }

    /// True after [`cancel`](Self::cancel), or once the issuing [`Generation`] has advanced.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.requested.load(Ordering::Acquire)
            || self
                .issued
                .as_ref()
                .is_some_and(|issued| issued.generation.load(Ordering::Acquire) != issued.value)
    }
}

/// A counter whose advance cancels every token issued before it (one per document in 5.4).
#[derive(Debug, Clone, Default)]
#[allow(dead_code, reason = "first used by document sync (task 5.4)")]
pub struct Generation(Arc<AtomicU64>);

#[allow(dead_code, reason = "first used by document sync (task 5.4)")]
impl Generation {
    /// Cancels every token issued so far.
    pub fn advance(&self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }

    /// A token that is cancelled by the next [`advance`](Self::advance).
    #[must_use]
    pub fn token(&self) -> CancelToken {
        CancelToken {
            requested: Arc::default(),
            issued: Some(Issued {
                generation: Arc::clone(&self.0),
                value: self.0.load(Ordering::Acquire),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_reaches_every_clone() {
        let token = CancelToken::new();
        let clone = token.clone();
        token.cancel();
        assert!(clone.is_cancelled());
    }

    #[test]
    fn advancing_the_generation_cancels_older_tokens_only() {
        let generation = Generation::default();
        let old = generation.token();
        generation.advance();
        let current = generation.token();
        assert!(old.is_cancelled());
        assert!(!current.is_cancelled());
    }
}

//! Session state: owned by the main loop, read by background tasks through a [`Snapshot`].

use crate::capabilities::PositionEncoding;

/// What the server knows about the client; local tasks get `&mut Session`.
#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) position_encoding: PositionEncoding,
}

impl Session {
    pub(crate) const fn new(position_encoding: PositionEncoding) -> Self {
        Self { position_encoding }
    }

    /// An immutable, cheap-to-clone view for a background task. Fields that grow large (documents,
    /// settings) are `Arc`ed when they are added, so this stays a few reference-count bumps.
    pub(crate) const fn snapshot(&self) -> Snapshot {
        Snapshot {
            position_encoding: self.position_encoding,
        }
    }
}

/// The part of the session a background task may read.
#[derive(Debug, Clone)]
pub(crate) struct Snapshot {
    #[expect(dead_code, reason = "read by background features from M1")]
    pub(crate) position_encoding: PositionEncoding,
}

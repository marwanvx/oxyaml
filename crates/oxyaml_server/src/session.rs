//! Session state: owned by the main loop, read by background tasks through a [`Snapshot`].

use std::sync::Arc;

use crossbeam_channel::Sender;
use gen_lsp_types::ClientCapabilities;
use lsp_server::Message;
use oxyaml_settings::Settings;

use crate::capabilities::PositionEncoding;
use crate::documents::Documents;
use crate::outgoing::Outgoing;

/// The client capabilities the server's own behaviour depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClientSupport {
    /// `workspace.configuration`: the server may pull settings with `workspace/configuration`.
    pub(crate) configuration: bool,
    /// yls registers for `didChangeConfiguration` only when this is set, and keys it on
    /// `textDocument.formatting.dynamicRegistration` (not on the capability of the registered
    /// method). Mirrored because a client can observe it.
    pub(crate) registers_config_changes: bool,
}

impl ClientSupport {
    pub(crate) fn from_capabilities(capabilities: &ClientCapabilities) -> Self {
        let configuration = capabilities
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.configuration)
            .unwrap_or(false);
        let formatting_registers = capabilities
            .text_document
            .as_ref()
            .and_then(|text_document| text_document.formatting.as_ref())
            .and_then(|formatting| formatting.dynamic_registration)
            .unwrap_or(false);
        Self {
            configuration,
            registers_config_changes: configuration && formatting_registers,
        }
    }
}

/// What the server knows about the client; local tasks get `&mut Session`.
#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) position_encoding: PositionEncoding,
    pub(crate) client: ClientSupport,
    /// Shared with snapshots; a change copies it only while a background task still holds one.
    pub(crate) settings: Arc<Settings>,
    /// Requests the server sent to the client and has not seen answered.
    pub(crate) outgoing: Outgoing,
    /// The open documents.
    pub(crate) documents: Documents,
}

impl Session {
    pub(crate) fn new(
        position_encoding: PositionEncoding,
        client: ClientSupport,
        sender: Sender<Message>,
    ) -> Self {
        Self {
            position_encoding,
            client,
            settings: Arc::new(Settings::default()),
            outgoing: Outgoing::new(sender),
            documents: Documents::default(),
        }
    }

    /// An immutable, cheap-to-clone view for a background task. Fields that grow large (documents)
    /// are `Arc`ed when they are added, so this stays a few reference-count bumps.
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            position_encoding: self.position_encoding,
            settings: Arc::clone(&self.settings),
            documents: self.documents.clone(),
        }
    }
}

/// The part of the session a background task may read.
#[derive(Debug, Clone)]
#[expect(dead_code, reason = "read by background features from M1")]
pub(crate) struct Snapshot {
    pub(crate) position_encoding: PositionEncoding,
    pub(crate) settings: Arc<Settings>,
    pub(crate) documents: Documents,
}

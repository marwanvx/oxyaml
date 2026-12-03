//! Settings intake (spec: server-lifecycle, "Settings intake"). yls reads settings from the
//! `workspace/configuration` pull only; `initializationOptions` and pushed settings are oxyaml
//! additions (docs/DIFFERENCES.md entries 6 and 7).

use std::sync::Arc;

use gen_lsp_types::{
    ConfigurationItem, ConfigurationParams, LspNotificationMethod, LspRequestMethod, Registration,
    RegistrationParams,
};
use lsp_server::Response;
use serde_json::{Value, json};

use crate::outgoing::Purpose;
use crate::session::Session;
use oxyaml_settings::{Sections, Settings};

/// Settings sent with `initialize` (`initializationOptions`, keyed by section name).
pub(crate) fn apply_initialization_options(settings: &mut Settings, options: &Value) {
    if options.is_object() {
        settings.apply(&Sections::from_keyed(options));
    }
}

/// `initialized`: follow yls and register for configuration changes, then pull the settings.
pub(crate) fn initialized(session: &mut Session, _params: &Value) {
    if session.client.configuration && session.client.formatting_registers {
        let registration = Registration {
            id: "oxyaml-didChangeConfiguration".to_owned(),
            method: LspNotificationMethod::WorkspaceDidChangeConfiguration
                .as_str()
                .to_owned(),
            // yls sends an empty object here.
            register_options: Some(json!({})),
        };
        session.outgoing.send(
            Purpose::Register,
            LspRequestMethod::ClientRegisterCapability,
            RegistrationParams {
                registrations: vec![registration],
            },
        );
    }
    if session.client.configuration {
        pull(session);
    } else {
        session.refresh_schemas(false);
        session.record_schema_settings();
        crate::schema_protocol::settings_applied(session);
    }
}

/// `workspace/didChangeWorkspaceFolders` (`workspaceFoldersChanged`): the folders are replaced, nothing is revalidated;
/// the associations follow the next time the settings are applied, as in yls.
pub(crate) fn did_change_workspace_folders(session: &mut Session, params: &Value) {
    if !session.client.workspace_folder_changes {
        return;
    }
    let added = crate::lifecycle::folders_of(&params["event"]["added"]);
    let removed = crate::lifecycle::folders_of(&params["event"]["removed"]);
    let folders = &mut session.workspace.folders;
    folders.retain(|folder| {
        !removed.iter().any(|gone| gone.uri == folder.uri)
            && !added.iter().any(|new| new.uri == folder.uri)
    });
    folders.extend(added);
}

/// `workspace/didChangeConfiguration`: pull again; a client that cannot be pulled from is trusted
/// to push the sections in `settings`.
pub(crate) fn did_change_configuration(session: &mut Session, params: &Value) {
    if session.client.configuration {
        pull(session);
    } else if let Some(pushed) = params.get("settings") {
        apply(session, &Sections::from_keyed(pushed));
    }
}

/// `schemaAssociationNotificationHandler`: replace the client's registrations and pull settings again.
pub(crate) fn schema_associations(session: &mut Session, params: &Value) {
    session.client_associations = Arc::new(params.clone());
    if session.client.configuration {
        pull(session);
    } else {
        session.refresh_schemas(true);
        session.maybe_refresh_code_lens();
        crate::diagnostics::revalidate_all(session);
        crate::schema_protocol::settings_applied(session);
    }
}

/// The answer to one of the server's requests.
pub(crate) fn response(session: &mut Session, response: Response) {
    let Some(purpose) = session.outgoing.complete(&response.id) else {
        return;
    };
    if purpose == Purpose::PullSettings {
        session.pulls_in_flight = session.pulls_in_flight.saturating_sub(1);
        if session.pulls_in_flight == 0 {
            session.pull_started = None;
        }
    }
    match (purpose, response.response_result) {
        (Purpose::PullSettings, Ok(result)) => apply(session, &Sections::from_pull(&result)),
        (Purpose::PullSettings, Err(error)) => {
            tracing::error!(error = %error.message, "settings pull failed");
            // the documents that waited for the settings are validated with the ones in force
            crate::diagnostics::revalidate_all(session);
        }
        (Purpose::RegisterFormatting(id), Ok(_)) => {
            session
                .formatter_registration
                .registered(&mut session.outgoing, id);
        }
        (Purpose::Register | Purpose::RegisterFormatting(_), Err(error)) => {
            tracing::error!(error = %error.message, "registration failed");
        }
        (Purpose::Refresh, Err(error)) => {
            tracing::error!(error = %error.message, "diagnostic refresh failed");
        }
        (Purpose::CodeLensRefresh, Err(error)) => {
            tracing::error!(error = %error.message, "codeLens refresh failed");
        }
        (Purpose::Register | Purpose::Refresh | Purpose::CodeLensRefresh, Ok(_)) => {}
    }
}

fn pull(session: &mut Session) {
    session.pulls_in_flight += 1;
    session
        .pull_started
        .get_or_insert_with(std::time::Instant::now);
    let items = Sections::NAMES
        .iter()
        .map(|name| ConfigurationItem {
            section: Some((*name).to_owned()),
            ..ConfigurationItem::default()
        })
        .collect();
    session.outgoing.send(
        Purpose::PullSettings,
        LspRequestMethod::WorkspaceConfiguration,
        ConfigurationParams { items },
    );
}

fn apply(session: &mut Session, sections: &Sections) {
    Arc::make_mut(&mut session.settings).apply(sections);
    session.settings_generation += 1;
    session.action_settings_configured = true;
    session.refresh_schemas(true);
    session.maybe_refresh_code_lens();
    // yls revalidates every open document whenever the settings change.
    crate::diagnostics::revalidate_all(session);
    crate::schema_protocol::settings_applied(session);
    if session.client.formatting_registers {
        session
            .formatter_registration
            .update(&mut session.outgoing, &sections.yaml);
    }
}

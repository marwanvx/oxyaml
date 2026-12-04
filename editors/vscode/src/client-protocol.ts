// Port of vscode-yaml's client-side custom protocol. See the extension LICENSE.
import * as vscode from "vscode";
import { LanguageClient, NotificationType, NotificationType0, RequestType, State } from "vscode-languageclient/node";
import { schemaAssociations, type SchemaAssociation } from "./schema-associations.js";
import type { SchemaContentProvider } from "./json-schema-content-provider.js";
import type { SchemaExtensionAPI } from "./schema-extension-api.js";
import type { SchemaStatusBar } from "./schema-status-bar-item.js";

const contentRequest = new RequestType<string, string, unknown>("vscode/content");
const schemaRequest = new RequestType<string, string[], unknown>("custom/schema/request");
const schemaContentRequest = new RequestType<string, string | undefined, unknown>("custom/schema/content");
const supportsSelection = new NotificationType0("yaml/supportSchemaSelection");
const registerContentRequest = new NotificationType0("yaml/registerContentRequest");
const registerCustomSchemaRequest = new NotificationType0("yaml/registerCustomSchemaRequest");
const storeInitialized = new NotificationType0("yaml/schema/store/initialized");
const associationNotification = new NotificationType<SchemaAssociation[]>("json/schemaAssociations");
const limitReached = new NotificationType<string>("yaml/resultLimitReached");
const readFileRequest = new RequestType<string, string, unknown>("fs/readFile");
const readUriRequest = new RequestType<string, string, unknown>("fs/readUri");

export function bindClientProtocol(
  client: LanguageClient,
  context: vscode.ExtensionContext,
  schemaApi: SchemaExtensionAPI,
  content: SchemaContentProvider,
  statusBar: SchemaStatusBar,
  output: vscode.LogOutputChannel,
): vscode.Disposable {
  const limits = new Set<string>();
  return vscode.Disposable.from(
    client.onRequest(schemaRequest, (resource) => schemaApi.requestCustomSchema(resource)),
    client.onRequest(schemaContentRequest, (uri) => schemaApi.requestCustomSchemaContent(uri)),
    client.onRequest(contentRequest, (uri) => content.getContent(uri)),
    client.onRequest(readUriRequest, (uri) => readFile(vscode.Uri.parse(uri))),
    client.onRequest(readFileRequest, async (path) => {
      try {
        return await readFile(vscode.Uri.file(path));
      } catch (error) {
        const folder = vscode.workspace.workspaceFolders?.[0];
        if (!folder || folder.uri.scheme === "file") {
          throw error;
        }
        return readFile(folder.uri.with({ path }));
      }
    }),
    client.onNotification(storeInitialized, () => {
      void statusBar.refresh().catch((error) => output.warn(String(error)));
    }),
    client.onNotification(limitReached, (message) => {
      if (!limits.has(message)) {
        limits.add(message);
        void showLimit(context, message)
          .catch((error) => output.warn(String(error)))
          .finally(() => limits.delete(message));
      }
    }),
  );
}

async function readFile(uri: vscode.Uri): Promise<string> {
  const bytes = await vscode.workspace.fs.readFile(uri);
  return new TextDecoder().decode(bytes);
}

async function showLimit(context: vscode.ExtensionContext, message: string): Promise<void> {
  const setting = "yaml.maxItemsComputed";
  const storageKey = "yaml.maxItemsExceededInformation";
  if (!context.globalState.get<boolean>(storageKey, true)) {
    return;
  }
  const settings = "Open Settings";
  const never = "Don't Show Again";
  const action = await vscode.window.showInformationMessage(
    `${message}\nUse setting '${setting}' to configure the limit.`, "Ok", settings, never,
  );
  if (action === never) {
    await context.globalState.update(storageKey, false);
  } else if (action === settings) {
    await vscode.commands.executeCommand("workbench.action.openSettings", setting);
  }
}

export async function registerClientProtocol(client: LanguageClient): Promise<void> {
  await client.sendNotification(registerContentRequest);
  await client.sendNotification(registerCustomSchemaRequest);
  await client.sendNotification(supportsSelection);
  await sendSchemaAssociations(client);
}

export async function sendSchemaAssociations(client: LanguageClient): Promise<void> {
  if (client.state === State.Running) {
    await client.sendNotification(associationNotification, schemaAssociations());
  }
}

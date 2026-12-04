import { existsSync } from "node:fs";
import * as vscode from "vscode";
import { DidChangeConfigurationNotification, LanguageClient, RevealOutputChannelOn, State } from "vscode-languageclient/node";
import { bindClientProtocol, registerClientProtocol, sendSchemaAssociations } from "./client-protocol.js";
import { ExtensionConflicts } from "./extension-conflicts.js";
import { SchemaContentProvider } from "./json-schema-content-provider.js";
import { Recommendations } from "./recommendations.js";
import { configureSchemaDetection } from "./schema-associations.js";
import { SchemaExtensionAPI } from "./schema-extension-api.js";
import { SchemaStatusBar } from "./schema-status-bar-item.js";
import { yamlLanguages } from "./yaml-documents.js";

interface Session {
  client: LanguageClient;
  executable: string;
  statusBar: SchemaStatusBar;
  subscriptions: vscode.Disposable;
}

export class OxyamlClient {
  readonly schemaApi: SchemaExtensionAPI;
  private readonly content: SchemaContentProvider;
  private readonly conflicts: ExtensionConflicts;
  private readonly recommendations: Recommendations;
  private session: Session | undefined;
  private pending = Promise.resolve();
  private disposed = false;

  constructor(
    private readonly context: vscode.ExtensionContext,
    private readonly bundledBinary: string,
    private readonly output: vscode.LogOutputChannel,
    private readonly traceOutput: vscode.LogOutputChannel,
  ) {
    this.conflicts = new ExtensionConflicts(output);
    this.schemaApi = new SchemaExtensionAPI(() => this.session?.client, () => {
      void this.refreshConfiguration();
    }, output);
    this.content = new SchemaContentProvider(context, this.schemaApi, output);
    this.recommendations = new Recommendations(context, () => this.isRunning(), output);

    context.subscriptions.push(
      this.recommendations,
      vscode.extensions.onDidChange(() => { void this.update(false, true); }),
      vscode.workspace.onDidChangeConfiguration((event) => {
        if (event.affectsConfiguration("oxyaml.path") || event.affectsConfiguration("oxyaml.trace.server")) {
          void this.update(true);
        } else if (event.affectsConfiguration("docker.extension.enableComposeLanguageServer")) {
          void this.refreshConfiguration();
        }
      }),
      vscode.workspace.onDidGrantWorkspaceTrust(() => { void this.update(true); }),
    );
  }

  isRunning(): boolean {
    return this.session?.client.state === State.Running;
  }

  get conflictMessage(): string | undefined {
    return this.conflicts.message;
  }

  get serverCommand(): string | undefined {
    return this.session?.executable;
  }

  configuredCommand(): string {
    return (vscode.workspace.isTrusted && vscode.workspace.getConfiguration("oxyaml").get<string>("path")?.trim())
      || this.bundledBinary;
  }

  async selectSchema(): Promise<void> {
    await this.session?.statusBar.select();
  }

  update(restart = false, extensionsChanged = false): Promise<void> {
    return this.schedule(async () => {
      if (this.disposed) {
        return;
      }
      if (this.conflicts.checkRedHat()) {
        await this.stopSession();
        return;
      }
      this.conflicts.checkLegacy();
      if (restart || this.session?.client.state === State.Stopped) {
        await this.stopSession();
      }
      if (!this.session) {
        await this.startSession();
      } else if (extensionsChanged) {
        await sendSchemaAssociations(this.session.client);
      }
    });
  }

  async dispose(): Promise<void> {
    this.disposed = true;
    await this.schedule(() => this.stopSession());
  }

  private schedule(operation: () => Promise<void>): Promise<void> {
    this.pending = this.pending.then(operation).catch((error) => {
      this.output.error(String(error));
    });
    return this.pending;
  }

  private refreshConfiguration(): Promise<void> {
    return this.schedule(async () => {
      const client = this.session?.client;
      if (client?.state === State.Running) {
        await client.sendNotification(DidChangeConfigurationNotification.type, { settings: null });
      }
    });
  }

  private async startSession(): Promise<void> {
    const executable = this.configuredCommand();
    if (executable === this.bundledBinary && !existsSync(executable)) {
      const message = `Bundled oxyaml binary not found at ${executable}. Set oxyaml.path to use a local binary.`;
      this.output.error(message);
      void vscode.window.showErrorMessage(message);
      return;
    }

    this.output.info(`Starting language server: ${executable} --stdio`);
    const watcher = vscode.workspace.createFileSystemWatcher("**/*.{json,yaml,eyaml,eyml,yml}");
    const explicitOxyamlTrace = vscode.workspace.getConfiguration("oxyaml").get<string>("trace.server", "off") !== "off";
    const client = new LanguageClient(explicitOxyamlTrace ? "oxyaml" : "yaml", "oxyaml", {
      command: executable,
      args: ["--stdio"],
      options: { env: process.env },
    }, {
      documentSelector: yamlLanguages.map((language) => ({ language })),
      diagnosticCollectionName: "oxyaml",
      synchronize: { fileEvents: watcher },
      outputChannel: this.output,
      traceOutputChannel: this.traceOutput,
      revealOutputChannelOn: RevealOutputChannelOn.Never,
      middleware: { workspace: { configuration: configureSchemaDetection } },
    });

    const statusBar = new SchemaStatusBar(client, this.output);
    let registered = Promise.resolve();
    const subscriptions = vscode.Disposable.from(
      watcher,
      statusBar,
      vscode.workspace.registerTextDocumentContentProvider("json-schema", this.content),
      bindClientProtocol(client, this.context, this.schemaApi, this.content, statusBar, this.output),
      client.onDidChangeState(({ newState }) => {
        if (newState === State.Running) {
          // The language client also signals Running on automatic reconnects.
          registered = client.start().then(() => registerClientProtocol(client));
          void registered.catch((error) => this.output.error(`Failed to register YAML protocol: ${String(error)}`));
        } else {
          void statusBar.refresh().catch((error) => this.output.warn(String(error)));
        }
      }),
    );
    this.session = { client, executable, statusBar, subscriptions };

    try {
      await client.start();
      await registered;
      this.recommendations.checkWorkspace();
    } catch (error) {
      this.output.error(`Failed to start oxyaml language server: ${String(error)}`);
      await this.stopSession();
    }
  }

  private async stopSession(): Promise<void> {
    const session = this.session;
    if (session) {
      this.session = undefined;
      try {
        session.subscriptions.dispose();
      } finally {
        await session.client.dispose();
      }
    }
  }
}

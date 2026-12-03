import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  RevealOutputChannelOn,
  ServerOptions,
  State,
} from "vscode-languageclient/node";

export const REDHAT_YAML_EXTENSION_ID = "redhat.vscode-yaml";

const BINARY_NAME = process.platform === "win32" ? "oxyaml.exe" : "oxyaml";

export interface OxyamlExtensionApi {
  isServerRunning(): boolean;
  getConflictMessage(): string | undefined;
  getServerCommand(): string | undefined;
}

interface ResolvedServer {
  command: string;
  isBundled: boolean;
}

function resolveServerCommand(context: vscode.ExtensionContext): ResolvedServer {
  const bundled = context.asAbsolutePath(path.join("bin", BINARY_NAME));
  if (vscode.workspace.isTrusted) {
    const configured = vscode.workspace.getConfiguration("oxyaml").get<string>("path")?.trim();
    if (configured) {
      return { command: configured, isBundled: false };
    }
  }
  return { command: bundled, isBundled: true };
}

export function isRedhatYamlEnabled(): boolean {
  return vscode.extensions.getExtension(REDHAT_YAML_EXTENSION_ID) !== undefined;
}

export async function activate(context: vscode.ExtensionContext): Promise<OxyamlExtensionApi> {
  const outputChannel = vscode.window.createOutputChannel("oxyaml", { log: true });
  const traceOutputChannel = vscode.window.createOutputChannel("oxyaml Trace", { log: true });
  context.subscriptions.push(outputChannel, traceOutputChannel);

  let client: LanguageClient | undefined;
  let fileWatcher: vscode.FileSystemWatcher | undefined;
  let serverCommand: string | undefined;
  let conflictMessage: string | undefined;
  let conflictNotified = false;
  let pendingStart: Promise<void> | undefined;

  async function showConflictNotification(): Promise<void> {
    if (conflictNotified) {
      return;
    }
    conflictNotified = true;
    const message =
      "Red Hat YAML (redhat.vscode-yaml) is enabled. Disable it for this workspace to use oxyaml.";
    conflictMessage = message;
    outputChannel.warn(message);

    const disableAction = "Disable for Workspace";
    const openAction = "Open Extension";
    void vscode.window.showWarningMessage(message, disableAction, openAction).then(async (choice) => {
      if (choice === disableAction) {
        try {
          await vscode.commands.executeCommand(
            "workbench.extensions.action.disableWorkspace",
            REDHAT_YAML_EXTENSION_ID,
          );
        } catch {
          await vscode.commands.executeCommand(
            "workbench.extensions.search",
            `@id:${REDHAT_YAML_EXTENSION_ID}`,
          );
        }
      } else if (choice === openAction) {
        await vscode.commands.executeCommand(
          "workbench.extensions.search",
          `@id:${REDHAT_YAML_EXTENSION_ID}`,
        );
      }
    });
  }

  async function startServer(): Promise<void> {
    if (isRedhatYamlEnabled()) {
      await showConflictNotification();
      return;
    }

    conflictNotified = false;
    conflictMessage = undefined;

    if (client) {
      return;
    }

    const resolved = resolveServerCommand(context);
    if (resolved.isBundled && !fs.existsSync(resolved.command)) {
      const missingMsg = `Bundled oxyaml binary not found at ${resolved.command}. Set oxyaml.path to use a local binary.`;
      outputChannel.error(missingMsg);
      void vscode.window.showErrorMessage(missingMsg);
      return;
    }

    serverCommand = resolved.command;
    outputChannel.info(`Starting language server: ${serverCommand} --stdio`);

    const serverOptions: ServerOptions = {
      command: serverCommand,
      args: ["--stdio"],
      options: { env: process.env },
    };

    fileWatcher?.dispose();
    fileWatcher = vscode.workspace.createFileSystemWatcher("**/*.{json,yaml,eyaml,eyml,yml}");

    const clientOptions: LanguageClientOptions = {
      documentSelector: [{ language: "yaml" }],
      synchronize: {
        configurationSection: ["yaml", "http", "[yaml]", "editor"],
        fileEvents: fileWatcher,
      },
      outputChannel,
      traceOutputChannel,
      revealOutputChannelOn: RevealOutputChannelOn.Never,
    };

    const nextClient = new LanguageClient("oxyaml", "oxyaml", serverOptions, clientOptions);
    client = nextClient;

    try {
      await nextClient.start();
    } catch (error) {
      client = undefined;
      serverCommand = undefined;
      outputChannel.error(`Failed to start oxyaml language server: ${String(error)}`);
      throw error;
    }
  }

  async function ensureStarted(): Promise<void> {
    if (pendingStart) {
      await pendingStart;
      return;
    }
    pendingStart = startServer().finally(() => {
      pendingStart = undefined;
    });
    await pendingStart;
  }

  async function restartServer(): Promise<void> {
    if (pendingStart) {
      await pendingStart;
    }
    const current = client;
    client = undefined;
    serverCommand = undefined;
    if (current) {
      await current.stop();
    }
    await ensureStarted();
  }

  context.subscriptions.push(
    vscode.extensions.onDidChange(() => {
      if (!isRedhatYamlEnabled() && !client) {
        void ensureStarted();
      }
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("oxyaml.path")) {
        void restartServer();
      }
    }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => {
      if (client) {
        void restartServer();
      }
    }),
    {
      dispose: () => {
        fileWatcher?.dispose();
        fileWatcher = undefined;
        const current = client;
        client = undefined;
        if (current) {
          void current.stop();
        }
      },
    },
  );

  await ensureStarted();

  return {
    isServerRunning: () => client !== undefined && client.state === State.Running,
    getConflictMessage: () => conflictMessage,
    getServerCommand: () => serverCommand,
  };
}

export function deactivate(): Promise<void> | undefined {
  return undefined;
}

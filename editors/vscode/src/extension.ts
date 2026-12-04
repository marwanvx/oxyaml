import { execFile } from "node:child_process";
import * as path from "node:path";
import { promisify } from "node:util";
import * as vscode from "vscode";
import { OxyamlClient } from "./language-client.js";
import type { ExtensionAPI } from "./schema-extension-api.js";
import { registerWorkspaceCheck } from "./workspace-check.js";

export interface OxyamlExtensionApi extends ExtensionAPI {
  isServerRunning(): boolean;
  getConflictMessage(): string | undefined;
  getServerCommand(): string | undefined;
}

const run = promisify(execFile);
let activeClient: OxyamlClient | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<OxyamlExtensionApi> {
  const name = process.platform === "win32" ? "oxyaml.exe" : "oxyaml";
  const bundledBinary = context.asAbsolutePath(path.join("bin", name));
  const output = vscode.window.createOutputChannel("oxyaml", { log: true });
  const traceOutput = vscode.window.createOutputChannel("oxyaml Trace", { log: true });
  const client = new OxyamlClient(context, bundledBinary, output, traceOutput);
  activeClient = client;

  context.subscriptions.push(
    output,
    traceOutput,
    registerWorkspaceCheck(bundledBinary, output),
    vscode.commands.registerCommand("yaml.select.json.schema", () => client.selectSchema()),
    vscode.commands.registerCommand("oxyaml.restartServer", () => client.update(true)),
    vscode.commands.registerCommand("oxyaml.showOutput", () => output.show()),
    vscode.commands.registerCommand("oxyaml.showVersion", async () => {
      try {
        const { stdout } = await run(client.serverCommand ?? client.configuredCommand(), ["--version"], { timeout: 5000 });
        const version = stdout.trim();
        output.info(version);
        void vscode.window.showInformationMessage(version);
        return version;
      } catch (error) {
        const message = `Could not read the oxyaml version: ${String(error)}`;
        output.error(message);
        void vscode.window.showErrorMessage(message);
        return undefined;
      }
    }),
  );

  await client.update();
  return {
    registerContributor: client.schemaApi.registerContributor.bind(client.schemaApi),
    modifySchemaContent: client.schemaApi.modifySchemaContent.bind(client.schemaApi),
    isServerRunning: () => client.isRunning(),
    getConflictMessage: () => client.conflictMessage,
    getServerCommand: () => client.serverCommand,
  };
}

export async function deactivate(): Promise<void> {
  const client = activeClient;
  activeClient = undefined;
  await client?.dispose();
}

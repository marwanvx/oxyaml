import * as assert from "node:assert";
import * as fs from "node:fs";
import * as path from "node:path";
import * as vscode from "vscode";
import type { OxyamlExtensionApi } from "../../extension.js";

const EXTENSION_ID = "marwanvx.oxyaml";
const REDHAT_ID = "redhat.vscode-yaml";

async function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

suite("oxyaml coexistence with redhat.vscode-yaml", () => {
  teardown(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("does not start oxyaml server and shows notification when redhat.vscode-yaml is enabled", async () => {
    const redhat = vscode.extensions.getExtension(REDHAT_ID);
    assert.ok(redhat, "Expected redhat.vscode-yaml to be installed and enabled in test profile");

    const workspaceFolder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(workspaceFolder, "Expected an open workspace folder");
    const docUri = vscode.Uri.file(path.join(workspaceFolder.uri.fsPath, "invalid.yaml"));
    const document = await vscode.workspace.openTextDocument(docUri);
    await vscode.window.showTextDocument(document);

    const extension = vscode.extensions.getExtension<OxyamlExtensionApi>(EXTENSION_ID);
    assert.ok(extension, `Extension ${EXTENSION_ID} not found`);
    const api = await extension.activate();

    assert.strictEqual(api.isServerRunning(), false, "oxyaml server must not start");
    assert.strictEqual(api.getServerCommand(), undefined, "no server command should be resolved");

    const conflictMessage = api.getConflictMessage();
    assert.ok(conflictMessage, "Expected conflict notification message to be shown");
    assert.ok(
      conflictMessage.includes(REDHAT_ID),
      `Expected conflict message to mention ${REDHAT_ID}, got: ${conflictMessage}`,
    );

    await sleep(1000);
    const markerPath = process.env.OXYAML_PROBE_MARKER;
    if (markerPath) {
      assert.strictEqual(
        fs.existsSync(markerPath),
        false,
        "oxyaml binary must not be spawned when redhat.vscode-yaml is enabled",
      );
    }
    assert.deepStrictEqual(
      vscode.languages.getDiagnostics(docUri),
      [],
      "Expected no oxyaml diagnostics when redhat.vscode-yaml is enabled",
    );
  });
});

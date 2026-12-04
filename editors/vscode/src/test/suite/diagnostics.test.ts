import * as assert from "node:assert";
import * as path from "node:path";
import * as vscode from "vscode";
import type { OxyamlExtensionApi } from "../../extension.js";

const EXTENSION_ID = "marwanvx.oxyaml";

async function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

suite("oxyaml diagnostics (clean profile)", () => {
  teardown(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("YAML file with schema modeline gets diagnostics from oxyaml", async () => {
    assert.strictEqual(
      vscode.extensions.getExtension("redhat.vscode-yaml"),
      undefined,
      "redhat.vscode-yaml must not be installed in diagnostics scenario",
    );

    const workspaceFolder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(workspaceFolder, "Expected an open workspace folder");
    const docUri = vscode.Uri.file(path.join(workspaceFolder.uri.fsPath, "invalid.yaml"));
    const document = await vscode.workspace.openTextDocument(docUri);
    await vscode.window.showTextDocument(document);

    const extension = vscode.extensions.getExtension<OxyamlExtensionApi>(EXTENSION_ID);
    assert.ok(extension, `Extension ${EXTENSION_ID} not found`);
    const api = await extension.activate();
    assert.strictEqual(api.isServerRunning(), true, "Expected oxyaml server to be running");
    assert.strictEqual(api.getConflictMessage(), undefined);

    let diagnostics = vscode.languages.getDiagnostics(docUri);
    const deadline = Date.now() + 15000;
    while (diagnostics.length === 0 && Date.now() < deadline) {
      await sleep(100);
      diagnostics = vscode.languages.getDiagnostics(docUri);
    }

    assert.ok(diagnostics.length > 0, "Expected diagnostics from oxyaml for invalid.yaml");
    assert.ok(
      diagnostics.some((d) => /integer/i.test(d.message)),
      `Expected integer schema diagnostic, got: ${diagnostics.map((d) => d.message).join("; ")}`,
    );
  });
});

import * as assert from "node:assert/strict";
import * as vscode from "vscode";

type RegisterContributor = (
  scheme: string,
  requestSchema: (resource: string) => string | undefined,
  requestContent: (uri: string) => Promise<string> | string,
  label?: string,
) => boolean;

async function openYaml(name: string, text: string): Promise<vscode.Uri> {
  const folder = vscode.workspace.workspaceFolders?.[0];
  assert.ok(folder);
  const uri = vscode.Uri.joinPath(folder.uri, name);
  await vscode.workspace.fs.writeFile(uri, Buffer.from(text));
  await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri));
  return uri;
}

async function assertDiagnostic(uri: vscode.Uri, expected: RegExp): Promise<void> {
  const deadline = Date.now() + 10000;
  while (Date.now() < deadline) {
    if (vscode.languages.getDiagnostics(uri).some(({ message }) => expected.test(message))) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`Expected ${expected} in diagnostics for ${uri}: ${JSON.stringify(vscode.languages.getDiagnostics(uri))}`);
}

suite("YAML schema contributors", () => {
  teardown(async () => {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
  });

  test("activation exports the Red Hat contributor API and retains it across restart", async () => {
    const extension = vscode.extensions.getExtension<{ registerContributor: RegisterContributor }>("marwanvx.oxyaml");
    assert.ok(extension);
    const api = await extension.activate();
    assert.equal(typeof api.registerContributor, "function");
    const scheme = "oxyaml-fixture";
    const uri = await openYaml("api-contributor.yaml", "apiVersion: example.test/v1\n");
    const schemaUri = `${scheme}://schema/settings.json`;
    assert.equal(api.registerContributor(
      "fallback-fixture",
      (resource) => resource === uri.toString() ? "fallback-fixture://schema/settings.json" : undefined,
      () => JSON.stringify({ type: "object", required: ["fromFallback"] }),
    ), true);
    const requestSchema = (resource: string) => resource === uri.toString() ? schemaUri : undefined;
    const requestContent = async (target: string) => {
      assert.equal(target, schemaUri);
      return JSON.stringify({ type: "object", required: ["fromContributorApi"] });
    };
    assert.equal(api.registerContributor(scheme, requestSchema, requestContent, "apiVersion: example.test/v1"), true);
    assert.equal(api.registerContributor(scheme, requestSchema, requestContent), false);
    await assertDiagnostic(uri, /fromContributorApi/);
    assert.ok(!vscode.languages.getDiagnostics(uri).some(({ message }) => /fromFallback/.test(message)));

    const schemaDocument = await vscode.workspace.openTextDocument(vscode.Uri.from({
      scheme: "json-schema",
      path: "/contributor.json",
      fragment: schemaUri,
    }));
    assert.match(schemaDocument.getText(), /\n {2}"required":/);

    await vscode.commands.executeCommand("oxyaml.restartServer");
    await assertDiagnostic(uri, /fromContributorApi/);
  });

  test("reads yamlValidation manifest associations from an installed extension", async () => {
    assert.ok(vscode.extensions.getExtension("oxyaml-fixtures.yaml-validation"));
    const uri = await openYaml("contributed-schema.yaml", "unrelated: true\n");
    await assertDiagnostic(uri, /fromExtensionManifest/);
  });
});

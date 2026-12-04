import * as assert from "node:assert/strict";
import * as vscode from "vscode";

type SchemaMappings = Record<string, string | string[]>;
const globalTarget = vscode.ConfigurationTarget.Global;
const workspaceTarget = vscode.ConfigurationTarget.Workspace;

async function retryAssertion(assertion: () => void): Promise<void> {
  const deadline = Date.now() + 10000;
  for (;;) {
    try {
      assertion();
      return;
    } catch (error) {
      if (Date.now() >= deadline) {
        throw error;
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

async function waitForValidation(uri: vscode.Uri, expected: boolean): Promise<void> {
  await retryAssertion(() => {
    const hasError = vscode.languages.getDiagnostics(uri).some((item) => /integer/i.test(item.message));
    assert.equal(hasError, expected, `Expected an integer validation diagnostic for ${uri.path} to be ${expected ? "present" : "absent"}`);
  });
}

async function selectSchema(row: number): Promise<void> {
  await vscode.commands.executeCommand("yaml.select.json.schema");
  for (let index = 0; index <= row; index++) {
    await vscode.commands.executeCommand("workbench.action.quickOpenSelectNext");
  }
  await vscode.commands.executeCommand("workbench.action.quickPickManyToggle");
  await vscode.commands.executeCommand("workbench.action.acceptSelectedQuickOpenItem");
}

suite("oxyaml schema selection (clean profile)", () => {
  test("turns off schema detection for one file and restores its glob association", async () => {
    const root = vscode.workspace.workspaceFolders?.[0]?.uri;
    assert.ok(root, "Expected an open workspace folder");
    const schema = "./schema.json";
    const glob = "*.picker.yaml";
    const active = vscode.Uri.joinPath(root, "selected.picker.yaml");
    const neighbor = vscode.Uri.joinPath(root, "another.picker.yaml");
    const unrelatedSchemas = { "./unused.json": "unused.yaml" };
    const unrelatedExclusion = "ignored.yaml";
    const yaml = vscode.workspace.getConfiguration("yaml");
    const previousSchemas = yaml.inspect<SchemaMappings>("schemas");
    const previousDisable = yaml.inspect<string | string[]>("disableSchemaDetection");
    const contents = Buffer.from('name: example\nport: "not-an-integer"\n');

    try {
      await yaml.update("schemas", { [schema]: glob }, globalTarget);
      await yaml.update("schemas", unrelatedSchemas, workspaceTarget);
      await yaml.update("disableSchemaDetection", unrelatedExclusion, workspaceTarget);
      await vscode.workspace.fs.writeFile(active, contents);
      await vscode.workspace.fs.writeFile(neighbor, contents);
      await vscode.window.showTextDocument(neighbor, { preview: false });
      await vscode.window.showTextDocument(active, { preview: false });
      await waitForValidation(active, true);
      await waitForValidation(neighbor, true);

      await selectSchema(0);
      await retryAssertion(() => {
        const settings = vscode.workspace.getConfiguration("yaml");
        assert.deepEqual(settings.inspect("disableSchemaDetection")?.workspaceValue, [unrelatedExclusion, active.toString()]);
        assert.deepEqual(settings.inspect("schemas")?.globalValue, { [schema]: [glob, `!${active.toString()}`] });
        assert.deepEqual(settings.inspect("schemas")?.workspaceValue, unrelatedSchemas);
      });
      await waitForValidation(active, false);
      await waitForValidation(neighbor, true);

      // The runner's extension fixture contributes a schema whose URI sorts before the workspace schemas.
      const fixtureSchema = vscode.extensions.getExtension("oxyaml-fixtures.yaml-validation");
      await selectSchema(fixtureSchema ? 2 : 1);
      await retryAssertion(() => {
        const settings = vscode.workspace.getConfiguration("yaml");
        assert.deepEqual(settings.inspect("disableSchemaDetection")?.workspaceValue, [unrelatedExclusion]);
        assert.deepEqual(settings.inspect("schemas")?.globalValue, { [schema]: [glob, active.toString()] });
        assert.deepEqual(settings.inspect("schemas")?.workspaceValue, unrelatedSchemas);
      });
      await waitForValidation(active, true);
    } finally {
      await vscode.commands.executeCommand("workbench.action.closeQuickOpen");
      await vscode.commands.executeCommand("workbench.action.closeAllEditors");
      await yaml.update("schemas", previousSchemas?.globalValue, globalTarget);
      await yaml.update("schemas", previousSchemas?.workspaceValue, workspaceTarget);
      await yaml.update("disableSchemaDetection", previousDisable?.workspaceValue, workspaceTarget);
      await vscode.workspace.fs.delete(active);
      await vscode.workspace.fs.delete(neighbor);
    }
  });
});

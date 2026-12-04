import * as assert from "node:assert";
import * as fs from "node:fs/promises";
import * as path from "node:path";
import * as vscode from "vscode";

suite("oxyaml workspace check", () => {
  test("publishes problems for unopened YAML files and clears them after a clean rerun", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, "Expected an open workspace folder");
    const config = path.join(folder.uri.fsPath, ".oxyaml.toml");
    const dir = await fs.mkdtemp(path.join(folder.uri.fsPath, "workspace check #"));
    const file = vscode.Uri.file(path.join(dir, "unopened file.yaml"));

    try {
      await fs.writeFile(
        config,
        "schemaStore.enable = false\nkubernetesCRDStore.enable = false\nstyle.flowSequence = 'forbid'\n",
        { flag: "wx" },
      );
      try {
        await fs.writeFile(file.fsPath, '"😀": [1]\nunused: &anchor null\n');
        assert.deepStrictEqual(vscode.languages.getDiagnostics(file), []);
        assert.ok(!vscode.workspace.textDocuments.some((doc) => doc.uri.toString() === file.toString()));

        await vscode.commands.executeCommand("oxyaml.checkWorkspace");

        const diagnostics = vscode.languages.getDiagnostics(file);
        const flow = diagnostics.find((diagnostic) => diagnostic.code === "flowSeq");
        assert.ok(flow, "Expected the CLI style error for the unopened file");
        assert.strictEqual(flow.severity, vscode.DiagnosticSeverity.Error);
        assert.ok(flow.range.isEqual(new vscode.Range(0, 6, 0, 9)));
        const unused = diagnostics.find((diagnostic) => /Unused anchor/.test(diagnostic.message));
        assert.ok(unused, "Expected the CLI information-level problem");
        assert.strictEqual(unused.severity, vscode.DiagnosticSeverity.Information);
        assert.deepStrictEqual(unused.tags, [vscode.DiagnosticTag.Unnecessary]);

        await fs.writeFile(file.fsPath, '"😀": 1\n');
        await vscode.commands.executeCommand("oxyaml.checkWorkspace");
        assert.deepStrictEqual(vscode.languages.getDiagnostics(file), []);
      } finally {
        await fs.unlink(config);
      }
    } finally {
      await fs.rm(dir, { recursive: true, force: true });
    }
  });
});

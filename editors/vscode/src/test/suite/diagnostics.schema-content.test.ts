import * as assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { once } from "node:events";
import { setTimeout as sleep } from "node:timers/promises";
import { gzipSync } from "node:zlib";
import * as vscode from "vscode";

const SCHEMA = '{"type":"object","properties":{"port":{"type":"integer"}}}';

function schemaView(uri: string): vscode.Uri {
  return vscode.Uri.from({
    scheme: "json-schema",
    path: `/${randomUUID()}.json`,
    fragment: uri,
  });
}

suite("oxyaml schema content", () => {
  test("validation and schema views share an HTTP ETag cache", async () => {
    const folder = vscode.workspace.workspaceFolders?.[0];
    assert.ok(folder, "Expected an open workspace folder");
    const documentUri = vscode.Uri.joinPath(folder.uri, `${randomUUID()}.yaml`);
    const schemaStore = vscode.workspace.getConfiguration("yaml.schemaStore", folder.uri);
    const previousSchemaStore = schemaStore.inspect<boolean>("enable")?.workspaceValue;

    const etags: (string | undefined)[] = [];
    const server = createServer((request, response) => {
      const etag = request.headers["if-none-match"];
      etags.push(etag);
      if (etags.length === 1) {
        response.writeHead(503, { "Retry-After": "0" }).end();
      } else if (etag === '"schema-v1"') {
        response.writeHead(304).end();
      } else {
        response
          .writeHead(200, {
            "Content-Type": "application/schema+json",
            "Content-Encoding": "gzip",
            ETag: '"schema-v1"',
          })
          .end(gzipSync(SCHEMA));
      }
    });
    server.listen(0, "127.0.0.1");

    try {
      await once(server, "listening");
      const address = server.address();
      assert.ok(address && typeof address !== "string");
      const schemaUri = `http://127.0.0.1:${address.port}/schema.json`;

      await schemaStore.update("enable", false, vscode.ConfigurationTarget.Workspace);
      const extension = vscode.extensions.getExtension("marwanvx.oxyaml");
      assert.ok(extension);
      await extension.activate();
      await vscode.workspace.fs.writeFile(
        documentUri,
        Buffer.from(`# yaml-language-server: $schema=${schemaUri}\nport: wrong\n`),
      );
      await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(documentUri));

      const deadline = Date.now() + 10000;
      let diagnostics = vscode.languages.getDiagnostics(documentUri);
      while (diagnostics.length === 0 && Date.now() < deadline) {
        await sleep(50);
        diagnostics = vscode.languages.getDiagnostics(documentUri);
      }
      assert.ok(
        diagnostics.some((diagnostic) => /integer/i.test(diagnostic.message)),
        `Expected an integer diagnostic, got: ${diagnostics.map((diagnostic) => diagnostic.message).join(", ")}`,
      );
      assert.deepEqual(etags.slice(0, 2), [undefined, undefined], "Expected validation to retry the first request");
      const firstViewRequest = etags.length;
      const online = await vscode.workspace.openTextDocument(schemaView(schemaUri));
      assert.equal(online.getText(), SCHEMA);
      // VS Code may open the view more than once; every request must reuse the cached ETag.
      const viewRequests = etags.slice(firstViewRequest);
      assert.ok(viewRequests.length > 0, "Expected the schema view to revalidate");
      assert.ok(viewRequests.every((etag) => etag === '"schema-v1"'), `Expected cached ETags, got: ${viewRequests.join(", ")}`);

      const closed = once(server, "close");
      server.close();
      server.closeAllConnections();
      await closed;
      // Use a fresh view URI so VS Code asks the provider again.
      const offline = await vscode.workspace.openTextDocument(schemaView(schemaUri));
      assert.equal(offline.getText(), SCHEMA);
    } finally {
      server.close();
      server.closeAllConnections();
      await vscode.commands.executeCommand("workbench.action.closeAllEditors");
      await vscode.workspace.fs.delete(documentUri).then(undefined, () => undefined);
      await schemaStore.update("enable", previousSchemaStore, vscode.ConfigurationTarget.Workspace);
    }
  });
});

// Schema viewing behavior follows vscode-yaml's json-schema-content-provider.ts. See the extension LICENSE.
import * as vscode from "vscode";
import { HttpSchemaCache } from "./schema-http.js";

interface SchemaContentApi {
  requestCustomSchemaContent(uri: string): string | Promise<string> | undefined;
}

export class SchemaContentProvider implements vscode.TextDocumentContentProvider {
  private readonly http: HttpSchemaCache;

  constructor(
    context: vscode.ExtensionContext,
    private readonly schemaApi: SchemaContentApi,
    output: vscode.LogOutputChannel,
  ) {
    this.http = new HttpSchemaCache(context.globalStorageUri.fsPath, output);
  }

  async provideTextDocumentContent(uri: vscode.Uri): Promise<string | undefined> {
    if (!uri.fragment) {
      void vscode.window.showErrorMessage(`Cannot Load content for: '${uri.toString()}' `);
      return undefined;
    }

    const source = vscode.Uri.parse(uri.fragment, true);
    const content = await this.readContent(uri.fragment, source, true);
    if (content === undefined) {
      void vscode.window.showErrorMessage(this.unknownSchema(uri.fragment, source));
    }
    return content;
  }

  async getContent(uri: string): Promise<string> {
    const source = vscode.Uri.parse(uri, true);
    const content = await this.readContent(uri, source, false);
    if (content === undefined) {
      throw new Error(this.unknownSchema(uri, source));
    }
    return content;
  }

  private async readContent(uri: string, source: vscode.Uri, formatCustom: boolean): Promise<string | undefined> {
    const scheme = source.scheme.toLowerCase();
    if (scheme === "http" || scheme === "https") {
      return this.http.load(uri);
    }
    if (scheme === "json-schema") {
      return undefined;
    }
    if (uri === "vscode://schemas/empty") {
      return "true";
    }
    if (scheme !== "file") {
      const content = await this.schemaApi.requestCustomSchemaContent(uri);
      if (content !== undefined) {
        return formatCustom && !content.includes("\n")
          ? JSON.stringify(JSON.parse(content), null, 2)
          : content;
      }
    }
    try {
      const bytes = await vscode.workspace.fs.readFile(source.with({ fragment: "" }));
      return new TextDecoder().decode(bytes);
    } catch (error) {
      if (error instanceof vscode.FileSystemError && (error.code === "FileNotFound" || error.code === "Unavailable")) {
        return undefined;
      }
      throw error;
    }
  }

  private unknownSchema(uri: string, source: vscode.Uri): string {
    return `Cannot Load content for: ${uri}. Unknown schema: '${source.scheme}'`;
  }
}

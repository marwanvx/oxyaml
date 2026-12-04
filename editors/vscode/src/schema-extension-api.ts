// Port of vscode-yaml's schema-extension-api.ts. See the extension LICENSE.
import * as vscode from "vscode";
import { LanguageClient, RequestType, State } from "vscode-languageclient/node";

type RequestSchema = (resource: string) => string | undefined | null;
type RequestContent = (uri: string) => string | Promise<string>;

const modifySchema = new RequestType<SchemaModification, void, void>("json/schema/modify");

export type SchemaModification = { schema: string; path: string; key: string } & (
  { action: 0 } | { action: 1; content: unknown }
);

export interface ExtensionAPI {
  registerContributor(scheme: string, requestSchema: RequestSchema, requestContent: RequestContent, label?: string): boolean;
  modifySchemaContent(modifications: SchemaModification): Promise<void>;
}

interface Contributor {
  requestSchema: RequestSchema;
  requestContent: RequestContent;
  label?: RegExp;
}

export class SchemaExtensionAPI implements ExtensionAPI {
  private readonly contributors = new Map<string, Contributor>();

  constructor(
    private readonly client: () => LanguageClient | undefined,
    private readonly changed: () => void,
    private readonly output: vscode.LogOutputChannel,
  ) {}

  registerContributor(scheme: string, requestSchema: RequestSchema, requestContent: RequestContent, label?: string): boolean {
    if (this.contributors.has(scheme)) {
      return false;
    }
    if (typeof requestSchema !== "function") {
      throw new Error("Illegal parameter for requestSchema.");
    }
    const [key, value] = label?.split(":") ?? [];
    const pattern = key && value ? `${key}:[\t ]+${value.trim().replaceAll(".", "\\.")}` : label;
    this.contributors.set(scheme, {
      requestSchema,
      requestContent,
      label: pattern ? new RegExp(pattern) : undefined,
    });
    this.changed();
    return true;
  }

  requestCustomSchema(resource: string): string[] {
    const matches: string[] = [];
    let text: string | undefined;
    for (const [scheme, contributor] of this.contributors) {
      try {
        const uri = contributor.requestSchema(resource);
        if (!uri) {
          continue;
        }
        if (contributor.label) {
          text ??= vscode.workspace.textDocuments.find((document) => document.uri.toString() === resource)?.getText();
          if (text !== undefined && contributor.label.test(text)) {
            return [uri];
          }
        }
        matches.push(uri);
      } catch (error) {
        this.output.warn(`Schema contributor "${scheme}" failed for ${resource}: ${String(error)}`);
      }
    }
    return matches;
  }

  requestCustomSchemaContent(uri: string): string | Promise<string> | undefined {
    return this.contributors.get(vscode.Uri.parse(uri).scheme)?.requestContent?.(uri);
  }

  async modifySchemaContent(modifications: SchemaModification): Promise<void> {
    const client = this.client();
    if (client?.state !== State.Running) {
      throw new Error("The oxyaml language server is not running.");
    }
    await client.sendRequest(modifySchema, modifications);
  }
}

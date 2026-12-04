/*
 * Derived from vscode-yaml's schema-status-bar-item.ts.
 * Copyright (c) Red Hat, Inc. All rights reserved.
 * Licensed under the MIT License. See LICENSE for license information.
 */
import * as vscode from "vscode";
import { type LanguageClient, RequestType, State } from "vscode-languageclient/node";
import { isYamlDocument } from "./yaml-documents.js";

type SchemaVersions = Record<string, string>;
type FilePatterns = string | string[];
type SchemaMappings = Record<string, FilePatterns>;

interface JsonSchema {
  uri: string;
  name?: string;
  description?: string;
  versions?: SchemaVersions;
}

interface MatchingJsonSchema extends JsonSchema {
  usedForCurrentFile: boolean;
  fromStore: boolean;
}

interface SchemaItem extends vscode.QuickPickItem {
  schema?: MatchingJsonSchema;
}

interface SchemaVersionItem extends vscode.QuickPickItem {
  uri: string;
}

const getSchemaRequest = new RequestType<string, JsonSchema[], void>("yaml/get/jsonSchema");
const getAllSchemasRequest = new RequestType<string, MatchingJsonSchema[], void>("yaml/get/all/jsonSchemas");
const schemaDeclarationPattern = /(?:#\s*(?:yaml-language-server\s*:\s*)?\$schema\s*(?:=|:)|^[ \t]*["']?\$schema["']?\s*:)/m;
const noSchemaLabel = "No JSON Schema";
const selectSchemaVersionButton = {
  iconPath: new vscode.ThemeIcon("versions"),
  tooltip: "Select schema version",
};

export class SchemaStatusBar implements vscode.Disposable {
  private readonly item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right);
  private readonly subscriptions: vscode.Disposable[];
  private picker: vscode.QuickInput | undefined;
  private refreshGeneration = 0;
  private selectionGeneration = 0;
  private savingSelection: Promise<void> | undefined;
  private disposed = false;

  constructor(
    private readonly client: LanguageClient,
    private readonly output: vscode.LogOutputChannel,
  ) {
    this.item.command = "yaml.select.json.schema";
    this.subscriptions = [
      vscode.window.onDidChangeActiveTextEditor(() => {
        this.item.hide();
        this.closeSelection();
        void this.refresh();
      }),
      vscode.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
        if (
          document === vscode.window.activeTextEditor?.document &&
          isYamlDocument(document) &&
          contentChanges.some(({ text, range }) =>
            schemaDeclarationPattern.test(text) ||
            schemaDeclarationPattern.test(document.lineAt(Math.min(range.start.line, document.lineCount - 1)).text),
          )
        ) {
          void this.refresh();
        }
      }),
      client.onDidChangeState(({ newState }) => {
        if (newState !== State.Running) {
          this.item.hide();
          this.closeSelection();
          this.refreshGeneration++;
        }
      }),
    ];
  }

  dispose(): void {
    this.disposed = true;
    this.closeSelection();
    this.item.dispose();
    vscode.Disposable.from(...this.subscriptions).dispose();
  }

  async refresh(): Promise<void> {
    const generation = ++this.refreshGeneration;
    const editor = vscode.window.activeTextEditor;
    if (!editor || !isYamlDocument(editor.document) || !this.isCurrent(editor)) {
      this.item.hide();
      return;
    }

    try {
      const fileUri = editor.document.uri.toString();
      const schemas = (await this.client.sendRequest(getSchemaRequest, fileUri)) ?? [];
      if (generation !== this.refreshGeneration || !this.isCurrent(editor)) {
        return;
      }

      let text = noSchemaLabel;
      let tooltip = "Select JSON Schemas";
      if (schemas.length === 1) {
        const schema = schemas[0];
        text = schema.name ?? schema.uri;
        const version = schema.versions
          ? findUsedVersion(schema.versions, schema.uri)
          : findSchemaStoreVersion((await this.client.sendRequest(getAllSchemasRequest, fileUri)) ?? [], schema.uri);
        if (version && !text.includes(version)) {
          text += `(${version})`;
        }
      } else if (schemas.length > 1) {
        text = "Multiple JSON Schemas";
        tooltip = `Validated using ${schemas.length} JSON schemas:\n${schemas.map((schema) => schema.name ?? schema.uri).join("\n")}`;
      }

      if (generation === this.refreshGeneration && this.isCurrent(editor)) {
        this.item.text = text;
        this.item.tooltip = tooltip;
        this.item.show();
      }
    } catch (error) {
      if (generation === this.refreshGeneration && this.isCurrent(editor)) {
        this.output.warn(`Failed to get JSON schemas for the active editor: ${String(error)}`);
      }
    }
  }

  async select(): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor || !isYamlDocument(editor.document)) {
      return;
    }
    if (this.savingSelection) {
      await this.savingSelection;
    }
    if (!this.isCurrent(editor)) {
      return;
    }

    this.closeSelection();
    const generation = this.selectionGeneration;
    const uri = editor.document.uri;
    try {
      const schemas = (await this.client.sendRequest(getAllSchemasRequest, uri.toString())) ?? [];
      if (generation === this.selectionGeneration && this.isCurrent(editor)) {
        this.showSchemaSelection(editor, uri, schemas);
      }
    } catch (error) {
      if (generation === this.selectionGeneration && this.isCurrent(editor)) {
        this.output.warn(`Failed to list JSON schemas for the active editor: ${String(error)}`);
      }
    }
  }

  private isCurrent(editor: vscode.TextEditor): boolean {
    return !this.disposed && this.client.isRunning() && editor === vscode.window.activeTextEditor;
  }

  private closeSelection(): void {
    this.selectionGeneration++;
    this.picker?.hide();
  }

  private showPicker(picker: vscode.QuickInput): void {
    this.picker = picker;
    picker.onDidHide(() => {
      if (this.picker === picker) {
        this.picker = undefined;
      }
      picker.dispose();
    });
    picker.show();
  }

  private showSchemaSelection(editor: vscode.TextEditor, uri: vscode.Uri, schemas: MatchingJsonSchema[]): void {
    const noSchemaItem: SchemaItem = { label: noSchemaLabel, alwaysShow: true };
    const items: SchemaItem[] = schemas.map((schema) => ({
      label: schema.name ?? schema.uri,
      description: schema.description,
      detail: schema.usedForCurrentFile ? "Used for current file$(check)" : "",
      alwaysShow: schema.usedForCurrentFile,
      buttons: schema.versions ? [selectSchemaVersionButton] : undefined,
      schema,
    }));
    items.sort((a, b) => schemaItemRank(a) - schemaItemRank(b) || a.label.localeCompare(b.label));
    const usedUris = schemas.filter((schema) => schema.usedForCurrentFile).map((schema) => schema.uri);
    const usedItems = items.filter((item) => item.schema?.usedForCurrentFile);

    const picker = vscode.window.createQuickPick<SchemaItem>();
    picker.items = [noSchemaItem, ...items];
    picker.canSelectMany = true;
    picker.selectedItems = usedItems.length > 0 && !isSchemaDetectionDisabled(uri) ? usedItems : [noSchemaItem];
    picker.placeholder = "Search JSON schema";
    picker.title = "Select JSON schemas";
    let previousSelection = picker.selectedItems;

    picker.onDidChangeSelection((selection) => {
      if (selection.length === 0) {
        picker.selectedItems = [noSchemaItem];
      } else if (selection.length > 1 && selection.includes(noSchemaItem)) {
        picker.selectedItems = previousSelection.includes(noSchemaItem)
          ? selection.filter((item) => item !== noSchemaItem)
          : [noSchemaItem];
      }
      previousSelection = picker.selectedItems;
    });
    picker.onDidTriggerItemButton(({ item, button }) => {
      if (button === selectSchemaVersionButton && item.schema?.versions && this.isCurrent(editor)) {
        const selected = pickedSchemaUris(picker);
        picker.hide();
        this.showVersionSelection(editor, uri, item.schema, item.schema.versions, selected, usedUris);
      }
    });
    picker.onDidAccept(() => void this.saveSelection(editor, uri, picker, pickedSchemaUris(picker), usedUris));
    this.showPicker(picker);
  }

  private showVersionSelection(
    editor: vscode.TextEditor,
    uri: vscode.Uri,
    schema: JsonSchema,
    versions: SchemaVersions,
    selected: string[],
    usedUris: string[],
  ): void {
    const picker = vscode.window.createQuickPick<SchemaVersionItem>();
    const usedVersion = findUsedVersion(versions, schema.uri);
    picker.items = Object.entries(versions).map(([version, versionUri]) => ({
      label: version + (version === usedVersion ? "$(check)" : ""),
      uri: versionUri,
    }));
    picker.title = `Select JSON Schema version for ${schema.name ?? schema.uri}`;
    picker.placeholder = "Version";
    picker.onDidChangeSelection(([item]) => {
      if (item) {
        const oldVersions = new Set([schema.uri, ...Object.values(versions)]);
        const remaining = selected.filter((selectedUri) => !oldVersions.has(selectedUri));
        void this.saveSelection(editor, uri, picker, [...remaining, item.uri], usedUris);
      }
    });
    this.showPicker(picker);
  }

  private async saveSelection(
    editor: vscode.TextEditor,
    uri: vscode.Uri,
    picker: vscode.QuickInput,
    selected: string[],
    usedUris: string[],
  ): Promise<void> {
    if (this.savingSelection || this.picker !== picker || !this.isCurrent(editor)) {
      return;
    }
    picker.enabled = false;
    picker.busy = true;
    this.savingSelection = writeSchemaUriMappings(uri, selected, usedUris)
      .catch((error) => this.output.error(`Failed to save JSON schema selection for ${uri.toString()}: ${String(error)}`))
      .finally(() => {
        this.savingSelection = undefined;
        if (this.picker === picker) {
          picker.hide();
        }
      });
    await this.savingSelection;
  }
}

function schemaItemRank(item: SchemaItem): number {
  if (item.schema?.usedForCurrentFile) {
    return item.schema.versions ? 0 : 1;
  }
  return 2;
}

function pickedSchemaUris(picker: vscode.QuickPick<SchemaItem>): string[] {
  return picker.selectedItems.flatMap(({ schema }) => (schema ? [schema.uri] : []));
}

function findUsedVersion(versions: SchemaVersions, uri: string): string {
  return Object.keys(versions).find((version) => versions[version] === uri) ?? "latest";
}

function findSchemaStoreVersion(schemas: JsonSchema[], uri: string): string | undefined {
  for (const { versions } of schemas) {
    if (versions) {
      const version = Object.keys(versions).find((label) => versions[label] === uri);
      if (version) {
        return version;
      }
    }
  }
  return undefined;
}

function getFilePatternCandidates(uri: vscode.Uri): Set<string> {
  const candidates = new Set([uri.toString(), uri.toString(true)]);
  if (uri.scheme === "file") {
    const relative = vscode.workspace.asRelativePath(uri, false);
    candidates.add(uri.fsPath);
    candidates.add(uri.fsPath.replaceAll("\\", "/"));
    candidates.add(relative);
    candidates.add(`./${relative}`);
    if (vscode.workspace.getWorkspaceFolder(uri)) {
      candidates.add(vscode.workspace.asRelativePath(uri, true));
    }
  }
  return candidates;
}

function asPatterns(value: FilePatterns | undefined): string[] {
  if (Array.isArray(value)) {
    return value.filter((pattern) => typeof pattern === "string");
  }
  return typeof value === "string" ? [value] : [];
}

function isSchemaDetectionDisabled(uri: vscode.Uri): boolean {
  const patterns = asPatterns(vscode.workspace.getConfiguration("yaml").get<FilePatterns>("disableSchemaDetection"));
  const candidates = getFilePatternCandidates(uri);
  return patterns.some((pattern) => candidates.has(pattern)) &&
    !patterns.some((pattern) => pattern.startsWith("!") && candidates.has(pattern.slice(1)));
}

function mightMatchFile(pattern: string, fileUri: string, candidates: Set<string>): boolean {
  if (pattern.startsWith("!")) {
    return false;
  }
  // The server anchors these globs to the end of the document URI.
  const literalSuffix = pattern.split(/[*?[\]{}\\]/).at(-1) ?? "";
  return literalSuffix === pattern
    ? candidates.has(pattern) || fileUri.endsWith(`/${pattern.replace(/^\//, "")}`)
    : fileUri.endsWith(literalSuffix);
}

async function writeSchemaUriMappings(uri: vscode.Uri, selectedUris: string[], usedUris: string[]): Promise<void> {
  // The server pulls YAML configuration without a scope URI.
  const yaml = vscode.workspace.getConfiguration("yaml");
  const mappings = yaml.inspect<SchemaMappings>("schemas");
  const exclusions = yaml.inspect<FilePatterns>("disableSchemaDetection");
  const scopes = [
    {
      target: vscode.ConfigurationTarget.Global,
      original: mappings?.globalValue ?? {},
      updated: { ...mappings?.globalValue },
      exclusions: exclusions?.globalValue,
    },
    {
      target: vscode.ConfigurationTarget.Workspace,
      original: mappings?.workspaceValue ?? {},
      updated: { ...mappings?.workspaceValue },
      exclusions: exclusions?.workspaceValue,
    },
  ];
  const fallback = vscode.workspace.workspaceFolders?.length ? scopes[1] : scopes[0];
  const fileUri = uri.toString();
  const filePatterns = getFilePatternCandidates(uri);
  const isExactNegation = (pattern: string) => pattern.startsWith("!") && filePatterns.has(pattern.slice(1));
  const deselectedUris = usedUris.filter((used) => !selectedUris.includes(used));

  for (const schemaUri of new Set([...selectedUris, ...deselectedUris])) {
    const isSelected = selectedUris.includes(schemaUri);
    const aliases = getFilePatternCandidates(vscode.Uri.parse(schemaUri));
    aliases.add(schemaUri);
    let existingMapping: { settings: SchemaMappings; key: string } | undefined;
    for (const { updated: settings } of scopes) {
      for (const key of Object.keys(settings).filter((entry) => aliases.has(entry))) {
        const before = asPatterns(settings[key]);
        const after = before.filter((pattern) => !isExactNegation(pattern) && (isSelected || !filePatterns.has(pattern)));
        if (isSelected) {
          existingMapping = { settings, key };
          if (before.length !== after.length) {
            settings[key] = after;
          }
        } else if (after.some((pattern) => !pattern.startsWith("!"))) {
          if (after.length !== before.length || !before.includes(`!${fileUri}`)) {
            settings[key] = [...after, `!${fileUri}`];
          }
        } else {
          delete settings[key];
        }
      }
    }
    if (isSelected && (!existingMapping || !usedUris.includes(schemaUri))) {
      const { settings, key } = existingMapping ?? { settings: fallback.updated, key: schemaUri };
      const before = asPatterns(settings[key]);
      if (!before.includes(fileUri)) {
        settings[key] = before.length ? [...before, fileUri] : fileUri;
      }
    }
  }

  for (const { original, updated, target } of scopes) {
    if (
      Object.keys(original).length !== Object.keys(updated).length ||
      Object.keys(updated).some((key) => original[key] !== updated[key])
    ) {
      await yaml.update("schemas", updated, target);
    }
  }

  const effectiveExclusions = [scopes[1], scopes[0]].find((scope) => scope.exclusions !== undefined) ?? fallback;
  for (const scope of scopes) {
    const before = asPatterns(scope.exclusions);
    let updated: string[];
    if (selectedUris.length === 0) {
      if (scope !== effectiveExclusions) {
        continue;
      }
      updated = before.filter((pattern) => !isExactNegation(pattern));
      if (!updated.includes(fileUri)) {
        updated.push(fileUri);
      }
    } else {
      updated = before.filter((pattern) => !filePatterns.has(pattern));
      if (
        scope === effectiveExclusions &&
        updated.some((pattern) => mightMatchFile(pattern, fileUri, filePatterns)) &&
        !updated.some(isExactNegation)
      ) {
        updated.push(`!${fileUri}`);
      }
    }
    if (updated.length !== before.length || updated.some((pattern, index) => pattern !== before[index])) {
      await yaml.update("disableSchemaDetection", updated, scope.target);
    }
  }
}

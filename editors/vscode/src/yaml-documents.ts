import type { TextDocument } from "vscode";

// Language IDs handled by vscode-yaml 2.0.0.
export const yamlLanguages = [
  "yaml",
  "yaml-textmate",
  "yaml-tmlanguage",
  "ansible",
  "azure-pipelines",
  "dockercompose",
  "github-actions-workflow",
  "home-assistant",
  "manifest-yaml",
  "spring-boot-properties-yaml",
];

export function isYamlDocument(document: TextDocument): boolean {
  return yamlLanguages.includes(document.languageId);
}

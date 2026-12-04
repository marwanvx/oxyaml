// Port of vscode-yaml's getSchemaAssociations and autoDisableSchemaDetection.ts.
import * as vscode from "vscode";
import type { ConfigurationRequest } from "vscode-languageclient/node";

export interface SchemaAssociation {
  fileMatch: string[];
  uri: string;
}

export function schemaAssociations(): SchemaAssociation[] {
  const associations: SchemaAssociation[] = [];
  for (const { packageJSON, extensionUri } of vscode.extensions.all) {
    const contributions: unknown = packageJSON?.contributes?.yamlValidation;
    if (!Array.isArray(contributions)) {
      continue;
    }
    for (const contribution of contributions) {
      if (!contribution || typeof contribution.url !== "string") {
        continue;
      }
      const { url } = contribution;
      const patterns: unknown = typeof contribution.fileMatch === "string"
        ? [contribution.fileMatch] : contribution.fileMatch;
      if (!Array.isArray(patterns) || !patterns.every((pattern): pattern is string => typeof pattern === "string")) {
        continue;
      }
      associations.push({
        uri: url.startsWith("./") ? vscode.Uri.joinPath(extensionUri, url).toString() : url,
        fileMatch: patterns.map((pattern) => {
          if (pattern.startsWith("%")) {
            return pattern.replace("%APP_SETTINGS_HOME%", "/User")
              .replace("%MACHINE_SETTINGS_HOME%", "/Machine")
              .replace("%APP_WORKSPACES_HOME%", "/Workspaces");
          }
          return /^(\w+:\/\/|\/|!)/.test(pattern) ? pattern : `/${pattern}`;
        }),
      });
    }
  }
  return associations;
}

function autoDisabledPatterns(): string[] {
  const patterns: string[] = [];
  if (vscode.extensions.getExtension("dbtlabsinc.dbt")) {
    patterns.push("**/dbt_project.yml", "**/dbt_project.yaml");
  }
  if (vscode.extensions.getExtension("docker.docker") &&
      vscode.workspace.getConfiguration("docker").get("extension.enableComposeLanguageServer", true)) {
    for (const stem of ["docker-compose", "compose"]) {
      patterns.push(`**/${stem}.yml`, `**/${stem}.yaml`, `**/${stem}.*.yml`, `**/${stem}.*.yaml`);
    }
  }
  if (vscode.extensions.getExtension("github.vscode-github-actions")) {
    for (const host of ["github", "gitea", "forgejo"]) {
      patterns.push(`**/.${host}/workflows/*.yml`, `**/.${host}/workflows/*.yaml`);
    }
  }
  if (vscode.extensions.getExtension("ms-azure-devops.azure-pipelines")) {
    patterns.push("azure-pipelines.yml", "azure-pipelines.yaml");
  }
  return patterns;
}

export const configureSchemaDetection: ConfigurationRequest.MiddlewareSignature = async (params, token, next) => {
  const configurations = await next(params, token);
  const automatic = autoDisabledPatterns();
  if (!Array.isArray(configurations) || automatic.length === 0) {
    return configurations;
  }
  return configurations.map((configuration, index) => {
    if (params.items[index]?.section !== "yaml" ||
        configuration === null || typeof configuration !== "object" || Array.isArray(configuration)) {
      return configuration;
    }
    const setting: unknown = configuration.disableSchemaDetection;
    const configured = Array.isArray(setting) ? setting.filter((value) => typeof value === "string")
      : typeof setting === "string" ? [setting] : [];
    return { ...configuration, disableSchemaDetection: [...new Set([...configured, ...automatic])] };
  });
};

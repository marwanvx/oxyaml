#!/usr/bin/env node
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXT_DIR = path.resolve(__dirname, "..");
const PACKAGE_JSON_PATH = path.join(EXT_DIR, "package.json");
const README_PATH = path.join(EXT_DIR, "README.md");

const BEGIN_MARKER = "<!-- BEGIN SETTINGS TABLE -->";
const END_MARKER = "<!-- END SETTINGS TABLE -->";

function formatDefault(schema) {
  if (!Object.prototype.hasOwnProperty.call(schema, "default")) {
    return "—";
  }
  const serialized = JSON.stringify(schema.default).replace(/\|/g, "\\|");
  return `\`${serialized}\``;
}

function formatDescription(schema) {
  const raw = (schema.markdownDescription ?? schema.description ?? "").trim();
  return raw
    .replace(/\r?\n-\s+/g, "<br>• ")
    .replace(/\r?\n+/g, " ")
    .replace(/\|/g, "\\|");
}

export function buildSettingsTable(pkg) {
  const properties = pkg.contributes?.configuration?.properties ?? {};
  const entries = Object.entries(properties).filter(
    ([key]) => key.startsWith("yaml.") || key.startsWith("oxyaml."),
  );

  const lines = [
    "| Setting | Default | Description |",
    "|---|---|---|",
    ...entries.map(
      ([key, schema]) =>
        `| \`${key}\` | ${formatDefault(schema)} | ${formatDescription(schema)} |`,
    ),
  ];
  return lines.join("\n");
}

export function renderReadmeWithTable(readmeText, tableMarkdown) {
  const beginIdx = readmeText.indexOf(BEGIN_MARKER);
  const endIdx = readmeText.indexOf(END_MARKER);
  if (beginIdx === -1 || endIdx === -1 || endIdx <= beginIdx) {
    throw new Error(
      `README.md must contain ${BEGIN_MARKER} and ${END_MARKER} markers`,
    );
  }
  const before = readmeText.slice(0, beginIdx + BEGIN_MARKER.length);
  const after = readmeText.slice(endIdx);
  return `${before}\n\n${tableMarkdown}\n\n${after}`;
}

function main() {
  const checkOnly = process.argv.includes("--check");
  const pkg = JSON.parse(fs.readFileSync(PACKAGE_JSON_PATH, "utf8"));
  const currentReadme = fs.readFileSync(README_PATH, "utf8");
  const table = buildSettingsTable(pkg);
  const expectedReadme = renderReadmeWithTable(currentReadme, table);

  if (checkOnly) {
    if (currentReadme !== expectedReadme) {
      console.error(
        "editors/vscode/README.md settings table is out of date. Run `node ./scripts/settings-table.mjs` in editors/vscode.",
      );
      process.exit(1);
    }
    return;
  }

  if (currentReadme !== expectedReadme) {
    fs.writeFileSync(README_PATH, expectedReadme, "utf8");
    console.log("Updated settings table in editors/vscode/README.md");
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}

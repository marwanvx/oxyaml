import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { downloadAndUnzipVSCode, runTests } from "@vscode/test-electron";

const EXT_DIR = path.resolve(__dirname, "../..");
const REPO_ROOT = path.resolve(EXT_DIR, "../..");
const BINARY_NAME = process.platform === "win32" ? "oxyaml.exe" : "oxyaml";

function ensureBundledBinary(): void {
  const dest = path.join(EXT_DIR, "bin", BINARY_NAME);
  if (fs.existsSync(dest)) {
    return;
  }
  const candidates = [
    process.env.OXYAML_BIN,
    path.join(REPO_ROOT, "target", "release", BINARY_NAME),
    path.join(REPO_ROOT, "target", "debug", BINARY_NAME),
  ].filter((p): p is string => Boolean(p));

  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.copyFileSync(candidate, dest);
      if (process.platform !== "win32") {
        fs.chmodSync(dest, 0o755);
      }
      return;
    }
  }
  throw new Error(
    `oxyaml binary not found; build it first or set OXYAML_BIN (checked ${candidates.join(", ")})`,
  );
}

function copyFixtures(targetWorkspace: string): void {
  const srcFixtures = path.join(EXT_DIR, "src", "testFixture");
  for (const file of ["schema.json", "invalid.yaml"]) {
    fs.copyFileSync(path.join(srcFixtures, file), path.join(targetWorkspace, file));
  }
}

async function runScenario(
  vscodeExecutablePath: string,
  scenario: "diagnostics" | "coexistence",
): Promise<void> {
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), `oxyaml-vscode-${scenario}-`));
  const userDataDir = path.join(tempRoot, "user-data");
  const extensionsDir = path.join(tempRoot, "extensions");
  const workspaceDir = path.join(tempRoot, "workspace");
  fs.mkdirSync(userDataDir, { recursive: true });
  fs.mkdirSync(extensionsDir, { recursive: true });
  fs.mkdirSync(workspaceDir, { recursive: true });
  copyFixtures(workspaceDir);

  const markerPath = path.join(tempRoot, "server-invoked.marker");
  if (scenario === "diagnostics") {
    fs.cpSync(
      path.join(EXT_DIR, "src", "testFixture", "stub-yaml-validation"),
      path.join(extensionsDir, "oxyaml-fixtures.yaml-validation-1.0.0"),
      { recursive: true },
    );
    fs.mkdirSync(path.join(workspaceDir, ".vscode"), { recursive: true });
    fs.writeFileSync(
      path.join(workspaceDir, ".vscode", "settings.json"),
      JSON.stringify({
        "yaml.schemaStore.enable": false,
        "yaml.kubernetesCRDStore.enable": false,
      }),
    );
  }

  if (scenario === "coexistence") {
    const stubSrc = path.join(EXT_DIR, "src", "testFixture", "stub-redhat-vscode-yaml");
    const stubDest = path.join(extensionsDir, "redhat.vscode-yaml-2.0.0");
    fs.cpSync(stubSrc, stubDest, { recursive: true });

    // Point oxyaml.path at a probe script so any accidental server spawn leaves a marker.
    const probeScript = path.join(tempRoot, "probe-oxyaml.js");
    fs.writeFileSync(
      probeScript,
      `require("fs").writeFileSync(${JSON.stringify(markerPath)}, "spawned"); process.exit(1);\n`,
    );
    const wrapper =
      process.platform === "win32"
        ? path.join(tempRoot, "probe-oxyaml.cmd")
        : path.join(tempRoot, "probe-oxyaml.sh");
    if (process.platform === "win32") {
      fs.writeFileSync(wrapper, `@echo off\r\n"${process.execPath}" "${probeScript}" %*\r\n`);
    } else {
      fs.writeFileSync(wrapper, `#!/bin/sh\nexec "${process.execPath}" "${probeScript}" "$@"\n`);
      fs.chmodSync(wrapper, 0o755);
    }
    fs.mkdirSync(path.join(workspaceDir, ".vscode"), { recursive: true });
    fs.writeFileSync(
      path.join(workspaceDir, ".vscode", "settings.json"),
      JSON.stringify({ "oxyaml.path": wrapper }, null, 2),
    );
  }

  try {
    await runTests({
      vscodeExecutablePath,
      extensionDevelopmentPath: EXT_DIR,
      extensionTestsPath: path.join(__dirname, "suite", "index.js"),
      extensionTestsEnv: {
        OXYAML_TEST_SCENARIO: scenario,
        OXYAML_PROBE_MARKER: markerPath,
      },
      launchArgs: [
        workspaceDir,
        "--user-data-dir",
        userDataDir,
        "--extensions-dir",
        extensionsDir,
        "--disable-workspace-trust",
        "--disable-telemetry",
        "--disable-gpu",
      ],
    });
  } finally {
    fs.rmSync(tempRoot, { recursive: true, force: true });
  }
}

async function main(): Promise<void> {
  ensureBundledBinary();
  const vscodeExecutablePath =
    process.env.VSCODE_EXECUTABLE_PATH || (await downloadAndUnzipVSCode("stable"));
  await runScenario(vscodeExecutablePath, "diagnostics");
  await runScenario(vscodeExecutablePath, "coexistence");
}

main().catch((err) => {
  console.error("VS Code integration tests failed:", err);
  process.exit(1);
});

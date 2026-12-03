#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXT_DIR = path.resolve(__dirname, "..");
const REPO_ROOT = path.resolve(EXT_DIR, "..", "..");

// TODO(task 6.1): wire release artifacts from cargo-dist into --artifacts-dir (do not publish here).
// Maps distribution spec Rust targets (openspec/changes/m5-release/specs/distribution/spec.md)
// to VS Code Marketplace / vsce --target platform identifiers.
export const DIST_TARGETS = [
  { rustTarget: "x86_64-unknown-linux-gnu", vsceTarget: "linux-x64", binary: "oxyaml" },
  { rustTarget: "aarch64-unknown-linux-gnu", vsceTarget: "linux-arm64", binary: "oxyaml" },
  { rustTarget: "x86_64-unknown-linux-musl", vsceTarget: "alpine-x64", binary: "oxyaml" },
  { rustTarget: "aarch64-unknown-linux-musl", vsceTarget: "alpine-arm64", binary: "oxyaml" },
  { rustTarget: "x86_64-apple-darwin", vsceTarget: "darwin-x64", binary: "oxyaml" },
  { rustTarget: "aarch64-apple-darwin", vsceTarget: "darwin-arm64", binary: "oxyaml" },
  { rustTarget: "x86_64-pc-windows-msvc", vsceTarget: "win32-x64", binary: "oxyaml.exe" },
  { rustTarget: "aarch64-pc-windows-msvc", vsceTarget: "win32-arm64", binary: "oxyaml.exe" },
];

function defaultTarget() {
  if (process.platform === "linux" && process.arch === "x64") return "linux-x64";
  if (process.platform === "linux" && process.arch === "arm64") return "linux-arm64";
  if (process.platform === "darwin" && process.arch === "x64") return "darwin-x64";
  if (process.platform === "darwin" && process.arch === "arm64") return "darwin-arm64";
  if (process.platform === "win32" && process.arch === "x64") return "win32-x64";
  if (process.platform === "win32" && process.arch === "arm64") return "win32-arm64";
  throw new Error(`Unsupported host platform: ${process.platform}-${process.arch}`);
}

function parseArgs(argv) {
  const opts = {
    target: undefined,
    binary: undefined,
    outDir: path.join(EXT_DIR, "dist"),
    artifactsDir: undefined,
    allTargets: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--target") {
      opts.target = argv[++i];
    } else if (arg === "--binary") {
      opts.binary = path.resolve(argv[++i]);
    } else if (arg === "--out-dir") {
      opts.outDir = path.resolve(argv[++i]);
    } else if (arg === "--artifacts-dir") {
      opts.artifactsDir = path.resolve(argv[++i]);
    } else if (arg === "--all-targets") {
      opts.allTargets = true;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

function findArtifactBinary(artifactsDir, entry) {
  const candidates = [
    path.join(artifactsDir, entry.rustTarget, entry.binary),
    path.join(artifactsDir, `oxyaml-${entry.rustTarget}`, entry.binary),
    path.join(artifactsDir, entry.vsceTarget, entry.binary),
  ];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) {
      return candidate;
    }
  }
  throw new Error(
    `Binary for ${entry.rustTarget} (${entry.vsceTarget}) not found under ${artifactsDir}; checked:\n  ${candidates.join("\n  ")}`,
  );
}

function packageOne(vsceTarget, binaryPath, outDir, binaryName) {
  if (!fs.existsSync(binaryPath)) {
    throw new Error(`Binary not found: ${binaryPath}`);
  }
  fs.mkdirSync(outDir, { recursive: true });
  const binDir = path.join(EXT_DIR, "bin");
  fs.rmSync(binDir, { recursive: true, force: true });
  fs.mkdirSync(binDir, { recursive: true });

  const destBinary = path.join(binDir, binaryName);
  fs.copyFileSync(binaryPath, destBinary);
  if (!vsceTarget.startsWith("win32-")) {
    fs.chmodSync(destBinary, 0o755);
  }

  const outFile = path.join(outDir, `oxyaml-${vsceTarget}.vsix`);
  const vsceBin = path.join(
    EXT_DIR,
    "node_modules",
    ".bin",
    process.platform === "win32" ? "vsce.cmd" : "vsce",
  );
  execFileSync(vsceBin, ["package", "--no-dependencies", "--target", vsceTarget, "-o", outFile], {
    cwd: EXT_DIR,
    stdio: "inherit",
  });
  console.log(`Packaged ${outFile}`);
}

const opts = parseArgs(process.argv.slice(2));
if (opts.allTargets) {
  if (!opts.artifactsDir) {
    throw new Error("--all-targets requires --artifacts-dir <dir>");
  }
  for (const entry of DIST_TARGETS) {
    const binaryPath = findArtifactBinary(opts.artifactsDir, entry);
    packageOne(entry.vsceTarget, binaryPath, opts.outDir, entry.binary);
  }
} else {
  const vsceTarget = opts.target ?? defaultTarget();
  const entry = DIST_TARGETS.find((item) => item.vsceTarget === vsceTarget);
  if (!entry) {
    throw new Error(`Unknown vsce target: ${vsceTarget}`);
  }
  const binaryPath =
    opts.binary ?? path.join(REPO_ROOT, "target", "release", entry.binary);
  packageOne(vsceTarget, binaryPath, opts.outDir, entry.binary);
}

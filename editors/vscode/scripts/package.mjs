#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXT_DIR = path.resolve(__dirname, "..");
const REPO_ROOT = path.resolve(EXT_DIR, "..", "..");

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
  if (process.platform === "linux" && process.arch === "x64") {
    return "linux-x64";
  }
  if (process.platform === "linux" && process.arch === "arm64") {
    return "linux-arm64";
  }
  if (process.platform === "darwin" && process.arch === "x64") {
    return "darwin-x64";
  }
  if (process.platform === "darwin" && process.arch === "arm64") {
    return "darwin-arm64";
  }
  if (process.platform === "win32" && process.arch === "x64") {
    return "win32-x64";
  }
  if (process.platform === "win32" && process.arch === "arm64") {
    return "win32-arm64";
  }
  throw new Error(`Unsupported host platform: ${process.platform}-${process.arch}`);
}

function parseArgs(argv) {
  const opts = {
    target: undefined,
    binary: undefined,
    outDir: path.join(EXT_DIR, "dist"),
    artifactsDir: undefined,
    allTargets: false,
    verifyOnly: undefined,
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
    } else if (arg === "--verify") {
      opts.verifyOnly = path.resolve(argv[++i]);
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

/** Reads ZIP central directory entries from a VSIX archive without external tools. */
export function readZipEntries(vsixPath) {
  const buf = fs.readFileSync(vsixPath);
  const minOffset = Math.max(0, buf.length - 65557);
  let eocdOffset = -1;
  for (let i = buf.length - 22; i >= minOffset; i -= 1) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset === -1) {
    throw new Error(`Invalid VSIX (missing ZIP EOCD): ${vsixPath}`);
  }

  const totalEntries = buf.readUInt16LE(eocdOffset + 10);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);
  const entries = [];
  let offset = cdOffset;
  for (let i = 0; i < totalEntries; i += 1) {
    if (buf.readUInt32LE(offset) !== 0x02014b50) {
      throw new Error(`Invalid ZIP central directory entry in ${vsixPath}`);
    }
    const compressionMethod = buf.readUInt16LE(offset + 10);
    const compressedSize = buf.readUInt32LE(offset + 20);
    const uncompressedSize = buf.readUInt32LE(offset + 24);
    const nameLength = buf.readUInt16LE(offset + 28);
    const extraLength = buf.readUInt16LE(offset + 30);
    const commentLength = buf.readUInt16LE(offset + 32);
    const localHeaderOffset = buf.readUInt32LE(offset + 42);
    const name = buf.toString("utf8", offset + 46, offset + 46 + nameLength);
    entries.push({
      name,
      compressionMethod,
      compressedSize,
      uncompressedSize,
      localHeaderOffset,
    });
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return { buf, entries };
}

function readZipEntryText(buf, entry) {
  const offset = entry.localHeaderOffset;
  if (buf.readUInt32LE(offset) !== 0x04034b50) {
    throw new Error(`Invalid ZIP local file header for ${entry.name}`);
  }
  const nameLength = buf.readUInt16LE(offset + 26);
  const extraLength = buf.readUInt16LE(offset + 28);
  const dataStart = offset + 30 + nameLength + extraLength;
  const compressed = buf.subarray(dataStart, dataStart + entry.compressedSize);
  if (entry.compressionMethod === 0) {
    return compressed.toString("utf8");
  }
  if (entry.compressionMethod === 8) {
    return inflateRawSync(compressed).toString("utf8");
  }
  throw new Error(`Unsupported ZIP compression method ${entry.compressionMethod} for ${entry.name}`);
}

/** Verifies a VSIX is target-specific (universal-free) and ships exactly one matching binary. */
export function verifyVsix(vsixPath, expectedTarget) {
  const { buf, entries } = readZipEntries(vsixPath);
  const manifestEntry = entries.find((item) => item.name === "extension.vsixmanifest");
  if (!manifestEntry) {
    throw new Error(`${vsixPath}: missing extension.vsixmanifest`);
  }
  const manifest = readZipEntryText(buf, manifestEntry);
  const targetMatch =
    manifest.match(/\bTargetPlatform="([^"]+)"/) ??
    manifest.match(/Id="Microsoft\.VisualStudio\.Code\.Manifest\.TargetPlatform"\s+Value="([^"]+)"/);
  const actualTarget = targetMatch?.[1];
  if (!actualTarget) {
    throw new Error(`${vsixPath}: VSIX is universal (no TargetPlatform in extension.vsixmanifest)`);
  }
  if (expectedTarget && actualTarget !== expectedTarget.vsceTarget) {
    throw new Error(
      `${vsixPath}: expected TargetPlatform "${expectedTarget.vsceTarget}", got "${actualTarget}"`,
    );
  }

  const targetEntry = expectedTarget ?? DIST_TARGETS.find((item) => item.vsceTarget === actualTarget);
  if (!targetEntry) {
    throw new Error(`${vsixPath}: unknown TargetPlatform "${actualTarget}"`);
  }

  const binFiles = entries.filter(
    (item) => item.name.startsWith("extension/bin/") && !item.name.endsWith("/"),
  );
  const expectedBinPath = `extension/bin/${targetEntry.binary}`;
  if (binFiles.length !== 1 || binFiles[0].name !== expectedBinPath) {
    throw new Error(
      `${vsixPath}: expected exactly [${expectedBinPath}], found [${binFiles.map((f) => f.name).join(", ")}]`,
    );
  }
  if (binFiles[0].uncompressedSize === 0) {
    throw new Error(`${vsixPath}: bundled binary ${expectedBinPath} is empty`);
  }

  const strayBinaries = entries.filter(
    (item) =>
      item.name !== expectedBinPath &&
      (item.name.endsWith("/oxyaml") || item.name.endsWith("/oxyaml.exe")),
  );
  if (strayBinaries.length > 0) {
    throw new Error(
      `${vsixPath}: unexpected extra binaries found: ${strayBinaries.map((f) => f.name).join(", ")}`,
    );
  }

  return { targetEntry, fileCount: entries.length, binarySize: binFiles[0].uncompressedSize };
}

function assertNoUniversalVsix(outDir) {
  if (!fs.existsSync(outDir)) {
    return;
  }
  for (const name of fs.readdirSync(outDir)) {
    if (!name.endsWith(".vsix")) {
      continue;
    }
    const fullPath = path.join(outDir, name);
    verifyVsix(fullPath);
  }
}

function packageOne(entry, binaryPath, outDir) {
  if (!fs.existsSync(binaryPath)) {
    throw new Error(`Binary not found: ${binaryPath}`);
  }
  fs.mkdirSync(outDir, { recursive: true });
  const binDir = path.join(EXT_DIR, "bin");
  fs.rmSync(binDir, { recursive: true, force: true });
  fs.mkdirSync(binDir, { recursive: true });

  const destBinary = path.join(binDir, entry.binary);
  fs.copyFileSync(binaryPath, destBinary);
  if (!entry.vsceTarget.startsWith("win32-")) {
    fs.chmodSync(destBinary, 0o755);
  }

  const outFile = path.join(outDir, `oxyaml-${entry.vsceTarget}.vsix`);
  const vsceBin = path.join(
    EXT_DIR,
    "node_modules",
    ".bin",
    process.platform === "win32" ? "vsce.cmd" : "vsce",
  );
  execFileSync(vsceBin, ["package", "--no-dependencies", "--target", entry.vsceTarget, "-o", outFile], {
    cwd: EXT_DIR,
    stdio: "inherit",
  });
  const verified = verifyVsix(outFile, entry);
  console.log(
    `Verified ${outFile} (${entry.vsceTarget} -> ${entry.rustTarget}, ${verified.fileCount} files, binary ${verified.binarySize} bytes)`,
  );
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.verifyOnly) {
    const verified = verifyVsix(opts.verifyOnly);
    console.log(
      `Verified ${opts.verifyOnly} (${verified.targetEntry.vsceTarget}, ${verified.fileCount} files, binary ${verified.binarySize} bytes)`,
    );
    return;
  }

  if (opts.allTargets) {
    if (!opts.artifactsDir) {
      throw new Error("--all-targets requires --artifacts-dir <dir>");
    }
    const binDir = path.join(EXT_DIR, "bin");
    try {
      for (const entry of DIST_TARGETS) {
        const binaryPath = findArtifactBinary(opts.artifactsDir, entry);
        packageOne(entry, binaryPath, opts.outDir);
      }
      assertNoUniversalVsix(opts.outDir);
    } finally {
      fs.rmSync(binDir, { recursive: true, force: true });
    }
    return;
  }

  const vsceTarget = opts.target ?? defaultTarget();
  const entry = DIST_TARGETS.find((item) => item.vsceTarget === vsceTarget);
  if (!entry) {
    throw new Error(`Unknown vsce target: ${vsceTarget}`);
  }
  const binaryPath = opts.binary ?? path.join(REPO_ROOT, "target", "release", entry.binary);
  packageOne(entry, binaryPath, opts.outDir);
  assertNoUniversalVsix(opts.outDir);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}

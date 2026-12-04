import { spawn } from "node:child_process";
import * as vscode from "vscode";
import type { Diagnostic, Range } from "vscode-languageclient";

interface CheckedDiagnostic extends Diagnostic {
  message: string;
}

interface CheckedFile {
  path: string;
  diagnostics: CheckedDiagnostic[];
}

const severities = {
  1: vscode.DiagnosticSeverity.Error,
  2: vscode.DiagnosticSeverity.Warning,
  3: vscode.DiagnosticSeverity.Information,
  4: vscode.DiagnosticSeverity.Hint,
};

const tags = {
  1: vscode.DiagnosticTag.Unnecessary,
  2: vscode.DiagnosticTag.Deprecated,
};

function toRange({ start, end }: Range): vscode.Range {
  return new vscode.Range(start.line, start.character, end.line, end.character);
}

function toDiagnostic(item: CheckedDiagnostic): vscode.Diagnostic {
  const severity = item.severity ?? 1;
  const diagnostic = new vscode.Diagnostic(toRange(item.range), item.message, severities[severity]);
  diagnostic.source = item.source;
  diagnostic.code = item.code;
  diagnostic.tags = item.tags?.map((tag) => tags[tag]);
  diagnostic.relatedInformation = item.relatedInformation?.map(({ location, message }) =>
    new vscode.DiagnosticRelatedInformation(
      new vscode.Location(vscode.Uri.parse(location.uri), toRange(location.range)),
      message,
    ),
  );
  return diagnostic;
}

function checkFolder(
  bundledBinary: string,
  cwd: string,
  signal: AbortSignal,
): Promise<{ stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    // Let the CLI use its default path so that an empty folder is a successful check.
    const child = spawn(bundledBinary, ["check", "--format", "json"], {
      cwd,
      signal,
      stdio: ["ignore", "pipe", "pipe"],
      windowsHide: true,
    });
    const stdout: string[] = [];
    const stderr: string[] = [];
    child.stdout.setEncoding("utf8").on("data", (text: string) => stdout.push(text));
    child.stderr.setEncoding("utf8").on("data", (text: string) => stderr.push(text));
    let processError: Error | undefined;
    child.once("error", (error) => {
      processError = error;
    });
    child.once("close", (code, exitSignal) => {
      const details = stderr.join("").trim();
      if (processError) {
        reject(processError);
      } else if ((code !== 0 && code !== 1) || stdout.length === 0) {
        reject(new Error(details || `oxyaml exited with ${exitSignal ?? code} without a report`));
      } else {
        resolve({ stdout: stdout.join(""), stderr: details });
      }
    });
  });
}

export function registerWorkspaceCheck(
  bundledBinary: string,
  output: vscode.LogOutputChannel,
): vscode.Disposable {
  const diagnostics = vscode.languages.createDiagnosticCollection("oxyaml workspace check");
  let running: { abort: AbortController; result: Promise<void> } | undefined;

  const command = vscode.commands.registerCommand("oxyaml.checkWorkspace", () => {
    if (running) {
      return running.result;
    }
    const workspaceFolders = vscode.workspace.workspaceFolders ?? [];
    const folders = workspaceFolders.filter((folder) => folder.uri.scheme === "file");
    if (folders.length === 0) {
      void vscode.window.showWarningMessage(
        "Open a workspace folder to check YAML files with oxyaml.",
      );
      return;
    }

    const abort = new AbortController();
    const result = vscode.window.withProgress(
      {
        location: vscode.ProgressLocation.Notification,
        title: "Checking YAML with oxyaml",
        cancellable: true,
      },
      async (progress, token) => {
        if (token.isCancellationRequested) {
          return;
        }
        const cancel = token.onCancellationRequested(() => abort.abort());
        try {
          let entries: [vscode.Uri, vscode.Diagnostic[]][] = [];
          let complete = true;
          let checkedFolders = 0;
          if (folders.length !== workspaceFolders.length) {
            output.warn("Workspace check skipped folders that are unavailable on the filesystem.");
            complete = false;
          }

          for (const folder of folders) {
            if (abort.signal.aborted) {
              return;
            }
            progress.report({ message: folder.name });
            try {
              const { stdout, stderr } = await checkFolder(
                bundledBinary, folder.uri.fsPath, abort.signal,
              );
              if (stderr) {
                output.warn(`[${folder.uri.fsPath}] ${stderr}`);
                complete = false;
              }
              const files = JSON.parse(stdout) as CheckedFile[];
              const folderEntries: [vscode.Uri, vscode.Diagnostic[]][] = [];
              for (const file of files) {
                const uri = vscode.Uri.joinPath(folder.uri, file.path);
                // In nested workspace folders, use the result from the closest root's check.
                if (file.diagnostics.length && vscode.workspace.getWorkspaceFolder(uri)?.index === folder.index) {
                  folderEntries.push([uri, file.diagnostics.map(toDiagnostic)]);
                }
              }
              entries = entries.concat(folderEntries);
              checkedFolders++;
            } catch (error) {
              if (abort.signal.aborted) {
                return;
              }
              output.error(`[${folder.uri.fsPath}] ${String(error)}`);
              complete = false;
            }
            progress.report({ increment: 100 / folders.length });
          }

          if (abort.signal.aborted) {
            return;
          }
          diagnostics.clear();
          diagnostics.set(entries);
          if (!complete) {
            const message = checkedFolders > 0
              ? "oxyaml could not check every YAML file."
              : "oxyaml could not check the workspace.";
            void vscode.window.showWarningMessage(message, "Show Output").then((choice) => {
              if (choice === "Show Output") {
                output.show();
              }
            });
          } else if (entries.length === 0) {
            void vscode.window.showInformationMessage("oxyaml found no YAML problems in the workspace.");
          }
          if (entries.length > 0) {
            await vscode.commands.executeCommand("workbench.panel.markers.view.focus");
          }
        } finally {
          cancel.dispose();
        }
      },
    );
    const done = Promise.resolve(result).finally(() => {
      running = undefined;
    });
    running = { abort, result: done };
    return done;
  });

  const foldersChanged = vscode.workspace.onDidChangeWorkspaceFolders(() => {
    running?.abort.abort();
    diagnostics.forEach((uri) => {
      if (!vscode.workspace.getWorkspaceFolder(uri)) {
        diagnostics.delete(uri);
      }
    });
  });

  return vscode.Disposable.from(command, foldersChanged, diagnostics, {
    dispose: () => running?.abort.abort(),
  });
}

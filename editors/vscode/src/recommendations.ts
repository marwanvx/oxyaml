// Port of vscode-yaml's recommendation/openShiftToolkit.ts. See the extension LICENSE.
import * as vscode from "vscode";

const toolkit = "redhat.vscode-openshift-connector";
const dismissed = "openshiftToolkitRecommendationDismissed";

export class Recommendations implements vscode.Disposable {
  private readonly subscriptions: vscode.Disposable;
  private showing = false;

  constructor(
    private readonly context: vscode.ExtensionContext,
    private readonly isRunning: () => boolean,
    private readonly output: vscode.LogOutputChannel,
  ) {
    this.subscriptions = vscode.Disposable.from(
      vscode.workspace.onDidOpenTextDocument(({ uri }) => {
        if (uri.path.toLowerCase().endsWith("/devfile.yaml")) {
          this.offerToolkit();
        }
      }),
      vscode.workspace.onDidChangeWorkspaceFolders(() => this.checkWorkspace()),
    );
  }

  dispose(): void {
    this.subscriptions.dispose();
  }

  checkWorkspace(): void {
    if (!this.canRecommend()) {
      return;
    }
    for (const folder of vscode.workspace.workspaceFolders ?? []) {
      const devfile = vscode.Uri.joinPath(folder.uri, "devfile.yaml");
      void vscode.workspace.fs.stat(devfile).then((stat) => {
        if ((stat.type & vscode.FileType.File) !== 0) {
          this.offerToolkit();
        }
      }, () => { /* The folder has no devfile. */ });
    }
  }

  private canRecommend(): boolean {
    return this.isRunning() &&
      vscode.workspace.getConfiguration("yaml").get("extension.recommendations", true) &&
      !this.context.globalState.get(dismissed, false) &&
      !vscode.extensions.getExtension(toolkit);
  }

  private offerToolkit(): void {
    if (this.showing || !this.canRecommend()) {
      return;
    }
    this.showing = true;
    void this.recommendToolkit().catch((error) => {
      this.output.warn(`OpenShift Toolkit recommendation failed: ${String(error)}`);
    }).finally(() => {
      this.showing = false;
    });
  }

  private async recommendToolkit(): Promise<void> {
    const install = "Install";
    const never = "Never";
    const action = await vscode.window.showInformationMessage(
      "The workspace has a devfile.yaml. Install OpenShift Toolkit for assistance with deploying to a cluster?",
      install, never, "Later",
    );
    if (action === never) {
      await this.context.globalState.update(dismissed, true);
    } else if (action === install) {
      await vscode.window.withProgress({
        location: vscode.ProgressLocation.Notification,
        title: "Installing OpenShift Toolkit…",
      }, () => vscode.commands.executeCommand("workbench.extensions.installExtension", toolkit));
      void vscode.window.showInformationMessage("OpenShift Toolkit installed.");
    }
  }
}

import * as vscode from "vscode";

export const REDHAT_YAML_EXTENSION_ID = "redhat.vscode-yaml";

// Port of vscode-yaml's extensionConflicts.ts. See the extension LICENSE.
const legacyConflicts = [
  "vscoss.vscode-ansible",
  "ms-vscode-deploy-azure.azure-deploy",
  "sysninja.vscode-ansible-mod",
  "haaaad.ansible",
];

export class ExtensionConflicts {
  private readonly prompted = new Set<string>();
  message: string | undefined;

  constructor(private readonly output: vscode.LogOutputChannel) {}

  checkRedHat(): boolean {
    if (!vscode.extensions.getExtension(REDHAT_YAML_EXTENSION_ID)) {
      this.message = undefined;
      return false;
    }
    if (!this.message) {
      this.message = "Red Hat YAML (redhat.vscode-yaml) is enabled. Disable it for this workspace to use oxyaml.";
      this.output.warn(this.message);
      void this.offerDisable(this.message).catch((error) => this.output.error(String(error)));
    }
    return true;
  }

  private async offerDisable(message: string): Promise<void> {
    const disable = "Disable for Workspace";
    const open = "Open Extension";
    const action = await vscode.window.showWarningMessage(message, disable, open);
    if (action === disable) {
      try {
        await vscode.commands.executeCommand("workbench.extensions.action.disableWorkspace", REDHAT_YAML_EXTENSION_ID);
        return;
      } catch {
        // Older VS Code builds may only expose workspace disable from the extension view.
      }
    }
    if (action === disable || action === open) {
      await vscode.commands.executeCommand("workbench.extensions.search", `@id:${REDHAT_YAML_EXTENSION_ID}`);
    }
  }

  checkLegacy(): void {
    const conflicts = legacyConflicts.flatMap((id) => {
      const extension = vscode.extensions.getExtension(id);
      return extension && !this.prompted.has(id) ? [extension] : [];
    });
    if (conflicts.length === 0) {
      return;
    }
    for (const { id } of conflicts) {
      this.prompted.add(id);
    }
    void this.offerUninstall(conflicts).catch((error) => this.output.error(String(error)));
  }

  private async offerUninstall(conflicts: readonly vscode.Extension<unknown>[]): Promise<void> {
    const names = conflicts.map(({ id, packageJSON }) => packageJSON.displayName ?? id).join(", ");
    const uninstall = "Uninstall";
    const action = await vscode.window.showInformationMessage(
      `YAML support from ${names} can conflict with oxyaml.`, uninstall,
    );
    if (action === uninstall) {
      for (const { id } of conflicts) {
        await vscode.commands.executeCommand("workbench.extensions.uninstallExtension", id);
      }
      if (conflicts.some(({ id }) => id === "ms-vscode-deploy-azure.azure-deploy")) {
        await vscode.commands.executeCommand("workbench.action.reloadWindow");
      }
    }
  }
}

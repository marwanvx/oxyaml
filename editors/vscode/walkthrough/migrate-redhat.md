# Migrate from Red Hat YAML

`oxyaml` is a drop-in replacement for `redhat.vscode-yaml`:

- **Keep your settings**: `yaml.schemas`, `yaml.schemaStore.*`, `yaml.kubernetesCRDStore.*`, `yaml.format.*`, `yaml.customTags`, and `# yaml-language-server: $schema=...` modelines work unchanged.
- **Keep contributor extensions**: Ansible, Docker Compose, Helm, and other extensions using the YAML schema contributor API work out of the box.
- **Disable Red Hat YAML**: If `redhat.vscode-yaml` is enabled, `oxyaml` waits and prompts you to disable it for the workspace so both servers do not compete.
- **Default formatter**: If `editor.defaultFormatter` points to `redhat.vscode-yaml`, switch it to `marwanvx.oxyaml`.

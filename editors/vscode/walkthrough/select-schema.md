# Select a schema

Click the **Schema** indicator in the bottom-right status bar or run **YAML: Select schema** (`yaml.select.json.schema`) to pick a schema and version for the active file.

You can also bind schemas explicitly:

- **Modeline** at the top of a YAML file:
  ```yaml
  # yaml-language-server: $schema=./schema.json
  ```
- **Workspace settings** in `.vscode/settings.json`:
  ```json
  {
    "yaml.schemas": {
      "https://json.schemastore.org/github-workflow.json": ".github/workflows/*.yml"
    }
  }
  ```

# Schema associations

Use `yaml.schemas` to map a schema path or URL to a filename or glob. In VS Code, place the association in `.vscode/settings.json`. To apply the same mapping in the checker, use [`.oxyaml.toml`](/docs/cli/config/).

```json
{
  "yaml.schemas": {
    "./schemas/service.json": "services/*.yaml"
  }
}
```

To select a schema directly in a YAML file, add a [modeline](/docs/configuration/modelines/).

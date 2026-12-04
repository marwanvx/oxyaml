# .oxyaml.toml

Commit an `.oxyaml.toml` file to configure the checker for a project. Settings use the same YAML option names as the [settings reference](/docs/configuration/settings/), with TOML tables for nested sections.

```toml
[yaml.schemaStore]
enable = false

[yaml.schemas]
"./schemas/service.json" = "services/*.yaml"
```

The [command-line reference](/docs/cli/) describes how the checker finds this file and how to override it with `--config`. See [Schema associations](/docs/configuration/schemas/) for file-level overrides.

# Check the whole workspace

Run **oxyaml: Check workspace** (`oxyaml.checkWorkspace`) from the Command Palette to validate every YAML file in your workspace—including files you have not opened yet.

- Runs `oxyaml check --format json` across each workspace folder.
- Publishes all diagnostics into the **Problems** panel and clears resolved issues on the next run.
- Reads the same `yaml.*` settings and `.oxyaml.toml` configuration you can run in CI.

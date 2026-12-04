# oxyaml pre-commit hook

Run [oxyaml](https://github.com/marwanvx/oxyaml) on staged YAML files using its PyPI wheel.

Add this to `.pre-commit-config.yaml`:

```yaml
repos:
  - repo: https://github.com/marwanvx/oxyaml-pre-commit
    rev: v1.0.0
    hooks:
      - id: oxyaml-check
```

Run `pre-commit install` to enable the hook. To check all tracked YAML files immediately, run
`pre-commit run oxyaml-check --all-files`. pre-commit installs the wheel into its isolated
Python environment. The hook requires a wheel for your OS and architecture.

To prepare the next mirror tag after the PyPI wheels are available, run `python3 update.py <version>`
and commit the updated hook pin and README before tagging `v<version>`.

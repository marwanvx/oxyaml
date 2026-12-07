# Kubernetes and Helm

oxyaml validates Kubernetes manifests with the same schemas as yaml-language-server: the built-in Kubernetes types and, for custom resources, the [CRDs catalog](https://github.com/datreeio/CRDs-catalog).

## Associate your manifests

Map your manifests to the `kubernetes` schema in `.oxyaml.toml`:

```toml
[yaml.schemas]
kubernetes = ["k8s/**/*.yaml", "rendered.yaml"]
```

oxyaml reads each document's `apiVersion` and `kind` and validates it against that resource's schema. Set `yaml.kubernetesVersion` to choose the Kubernetes version of the built-in types.

## Custom resources

For a custom resource, oxyaml downloads the schema for its group, version and kind from the CRDs catalog and caches it on disk. It does not contact your cluster. If your clusters run CRD versions the catalog does not have, publish your own catalog with the same layout and point `yaml.kubernetesCRDStore.url` at it, or select a schema for a file with `yaml.schemas` or a [modeline](/docs/configuration/modelines/).

## Your own CRDs

If your cluster runs private CRDs or versions that differ from the public catalog, export them with `kubectl` or point `yaml.kubernetesCRDs` at CRD manifests in your repository (such as a Helm chart's `crds/` directory):

```sh
kubectl get crd -o yaml > crds.yaml
```

```toml
[yaml]
kubernetesCRDs = ["crds.yaml", "charts/*/crds/*.yaml"]

[yaml.kubernetesCRDStore]
enable = false

[yaml.schemas]
kubernetes = ["k8s/**/*.yaml"]
```

Relative entries resolve against the directory containing `.oxyaml.toml` (or the workspace root in your editor). Both `CustomResourceDefinition` documents (including multi-document files) and `kubectl`'s `kind: List` output are supported, and local CRDs take precedence over the remote catalog without requiring network access.

## Helm charts

Helm templates are not YAML until Helm renders them, so a directory walk skips the `templates/` folder of every chart (a folder next to a `Chart.yaml`) and says so on standard error. `Chart.yaml`, `values.yaml` and the rest of the chart are still checked.

Check the rendered output instead. `-` reads standard input, and `--stdin-filename` gives it the name your schema associations match:

```sh
helm template my-release ./chart | oxyaml check - --stdin-filename rendered.yaml
```

In CI, add `--format sarif` to send the results to [code scanning](/docs/ci/sarif/).

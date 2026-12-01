# Security policy

## Reporting a vulnerability
Report privately through GitHub:
[Security → Report a vulnerability](https://github.com/marwanvx/oxyaml/security/advisories/new).
Do not open a public issue. You will get an answer within 7 days.

## Supported versions
Only the latest release gets fixes. Before 1.0 there are no releases.

## Scope
oxyaml reads untrusted input: YAML files and JSON Schemas fetched over the network or from disk.
A crash, hang, excessive memory use, or file or network access outside the configured schema
sources caused by such input is a security issue.

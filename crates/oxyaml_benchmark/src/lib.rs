//! Inputs for the instruction-count benchmarks in `benches/`.
//!
//! `bench_input` is a port of `tools/bench/gen.mjs` (same text, byte for byte; the test below
//! pins the sizes), so CI needs neither Node nor a download and the numbers stay comparable with
//! `tools/bench/drive.mjs`. `small` is 20 Deployments (about 500 lines), `big` is 2000 (about
//! 50k lines).

use std::fmt::Write;

/// Number of Deployments in `small.yaml`.
pub const SMALL: usize = 20;
/// Number of Deployments in `big.yaml`.
pub const BIG: usize = 2000;

/// `count` Kubernetes Deployments as one multi-document YAML file.
#[must_use]
pub fn bench_input(count: usize) -> String {
    let mut out = String::with_capacity(count * 580);
    for i in 0..count {
        if i > 0 {
            out.push_str("---\n");
        }
        write!(
            out,
            "apiVersion: apps/v1
kind: Deployment
metadata:
  name: app-{i}
  labels: {{app: app-{i}, tier: backend}}
spec:
  replicas: 3
  selector:
    matchLabels: {{app: app-{i}}}
  template:
    metadata:
      labels: {{app: app-{i}}}
    spec:
      containers:
        - name: web
          image: nginx:1.27
          ports: [{{containerPort: 80}}]
          env:
            - {{name: MODE, value: prod}}
            - {{name: LEVEL, value: \"{i}\"}}
          resources:
            limits: {{cpu: 500m, memory: 256Mi}}
          readinessProbe:
            httpGet: {{path: /healthz, port: 80}}
"
        )
        .expect("writing to a String cannot fail");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sizes of `tools/bench/results/{small,big}.yaml` written by `gen.mjs`.
    #[test]
    fn matches_gen_mjs_output_sizes() {
        assert_eq!(bench_input(SMALL).len(), 11446);
        assert_eq!(bench_input(BIG).len(), 1_164_446);
    }
}

// Generates bench inputs: node tools/bench/gen.mjs [out-dir]   (default tools/bench/results, git-ignored)
// small.yaml = 20 Deployments (~500 lines), big.yaml = 2000 Deployments (~50k lines),
// plus deployment.json, the Kubernetes v1.33 Deployment schema (drive.mjs associates it by setting),
// pinned to one commit of yannh/kubernetes-json-schema so numbers stay comparable.
import fs from 'node:fs'; import path from 'node:path';
const out = process.argv[2] ?? 'tools/bench/results';
fs.mkdirSync(out, { recursive: true });
const dep = (i) => `apiVersion: apps/v1
kind: Deployment
metadata:
  name: app-${i}
  labels: {app: app-${i}, tier: backend}
spec:
  replicas: 3
  selector:
    matchLabels: {app: app-${i}}
  template:
    metadata:
      labels: {app: app-${i}}
    spec:
      containers:
        - name: web
          image: nginx:1.27
          ports: [{containerPort: 80}]
          env:
            - {name: MODE, value: prod}
            - {name: LEVEL, value: "${i}"}
          resources:
            limits: {cpu: 500m, memory: 256Mi}
          readinessProbe:
            httpGet: {path: /healthz, port: 80}
`;
const schema = path.resolve(out, 'deployment.json');
const mk = (n) => Array.from({ length: n }, (_, i) => dep(i)).join('---\n');
fs.writeFileSync(path.join(out, 'small.yaml'), mk(20));
fs.writeFileSync(path.join(out, 'big.yaml'), mk(2000));
const SCHEMA_URL =
  'https://raw.githubusercontent.com/yannh/kubernetes-json-schema/e62c03bd5a52fd34ff6ac28d083e2a300e0ae7c1/v1.33.0-standalone-strict/deployment-apps-v1.json';
if (!fs.existsSync(schema)) {
  const res = await fetch(SCHEMA_URL);
  if (!res.ok) throw new Error(`schema download failed: ${res.status}`);
  fs.writeFileSync(schema, await res.text());
}
console.log('wrote', out);

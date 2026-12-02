// Category "schema-protocol": exercise yls's schema selection and custom schema client protocol over
// representative workflow, Kubernetes, modeline, and multi-document corpus files.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { defaultSettings } from '../../lsp/client.mjs';
import { vscodeCapabilities } from '../../lsp/capabilities.mjs';

const HTTP_SCHEMA = 'https://schema-protocol.test/kubernetes.json';
const CUSTOM_SCHEMA = 'foo://bar/schema-sequence.json';
const CUSTOM_SCHEMA_2 = 'foo://bar/schema-workflow.json';

const scenarios = {
  workflow: 'smoke/schemastore/src/test/github-workflow/issues-activity-types.yaml',
  kubernetes: 'smoke/k8s-website/content/en/examples/application/ssa/nginx-deployment-no-replicas.yaml',
  modeline: 'yls-tests/schemaValidation-55.yaml',
  'multi-document': 'yls-tests/multipleDocuments-1.yaml',
};

const schemaForKubernetes = (reload) => JSON.stringify({
  title: reload ? 'Reloaded protocol schema' : 'Kubernetes protocol schema',
  description: 'Schema returned by the client content request.',
  versions: ['schema-protocol-v1'],
  type: 'object',
  properties: {
    apiVersion: { type: 'string' },
    kind: { type: 'string' },
  },
  ...(reload ? { required: ['afterDeleteAll'] } : {}),
});

const schemaForSequence = JSON.stringify({
  title: 'Custom sequence schema',
  description: 'Custom provider schema for each YAML document.',
  versions: ['sequence-v1'],
  schemaSequence: [
    { $ref: '#/definitions/missing' },
    { type: 'object', properties: { cwd: { type: 'string' } } },
  ],
});

const schemaForWorkflow = JSON.stringify({
  title: 'Additional custom schema',
  description: 'A second schema returned by the custom provider.',
  versions: ['workflow-v1'],
  type: 'object',
  properties: { cwd: { type: 'string' } },
});

const oneParam = (params) => Array.isArray(params) ? params[0] : params;

function result(response) {
  return response.error ? { error: response.error } : response.result ?? null;
}

function pushCapabilities() {
  const caps = vscodeCapabilities();
  delete caps.textDocument.diagnostic;
  delete caps.workspace.diagnostics;
  return caps;
}

async function open(client, uri, text) {
  const pending = client.diagnostics(uri, 1, { timeoutMs: 15000 });
  client.notify('textDocument/didOpen', { textDocument: { uri, languageId: 'yaml', version: 1, text } });
  const message = await pending;
  return message ? message.params.diagnostics : { timeout: true };
}

async function change(client, uri, version, text) {
  const pending = client.diagnostics(uri, version, { timeoutMs: 15000 });
  client.notify('textDocument/didChange', { textDocument: { uri, version }, contentChanges: [{ text }] });
  const message = await pending;
  return message ? message.params.diagnostics : { timeout: true };
}

export default {
  name: 'schema-protocol',
  perFile: false,
  inputs: Object.keys(scenarios),
  settings(ctx) {
    const settings = defaultSettings({ schemas: { [HTTP_SCHEMA]: ['nginx-deployment-no-replicas.yaml'] } });
    settings.yaml.kubernetesCRDStore = { enable: false };
    return settings;
  },
  async run(ctx, scenario) {
    const rel = scenarios[scenario];
    const filePath = path.join(ctx.corpusRoot, rel);
    const fileUri = pathToFileURL(filePath).href;
    const text = fs.readFileSync(filePath, 'utf8');
    const contentRequests = { vscode: [], customSchema: [], provider: [] };
    let reloadAfterDeleteAll = false;

    const handlers = {
      'vscode/content': async (uri) => {
        contentRequests.vscode.push(uri);
        uri = oneParam(uri);
        if (uri !== HTTP_SCHEMA) throw new Error('unhandled vscode/content URL: ' + uri);
        return schemaForKubernetes(reloadAfterDeleteAll);
      },
      'custom/schema/request': async (resource) => {
        contentRequests.provider.push(resource);
        if (scenario === 'workflow') return CUSTOM_SCHEMA;
        if (scenario === 'multi-document') return [CUSTOM_SCHEMA, CUSTOM_SCHEMA_2];
        return null;
      },
      'custom/schema/content': async (uri) => {
        contentRequests.customSchema.push(uri);
        uri = oneParam(uri);
        if (uri === CUSTOM_SCHEMA) return schemaForSequence;
        if (uri === CUSTOM_SCHEMA_2) return schemaForWorkflow;
        throw new Error('unhandled custom/schema/content URL: ' + uri);
      },
    };

    const client = ctx.spawn(ctx.settings, handlers);
    const schemaInitialized = client.waitNotification('yaml/schema/store/initialized', () => true, { timeoutMs: 10000 });
    try {
      const rootUri = pathToFileURL(ctx.corpusRoot).href;
      const initialized = await client.request('initialize', {
        processId: process.pid,
        clientInfo: { name: 'oxyaml-parity', version: '0' },
        rootUri,
        workspaceFolders: [{ uri: rootUri, name: 'corpus' }],
        capabilities: pushCapabilities(),
        initializationOptions: ctx.initializationOptions,
      });
      client.notify('initialized', {});
      client.notify('yaml/registerContentRequest');
      client.notify('yaml/registerCustomSchemaRequest');
      client.notify('yaml/supportSchemaSelection');
      client.notify('workspace/didChangeConfiguration', { settings: ctx.settings });
      const storeInitialized = await schemaInitialized;
      if (initialized.error) return { initializeError: initialized.error };

      const diagnostics = await open(client, fileUri, text);
      const appliedSchemas = result(await client.request('yaml/get/jsonSchema', fileUri));
      const allSchemas = result(await client.request('yaml/get/all/jsonSchemas', fileUri));

      let modifications = null;
      let afterAdd = null;
      let afterDelete = null;
      let afterDeleteAll = null;
      let selectionAfterDeleteAll = null;
      if (scenario === 'kubernetes') {
        modifications = {
          add: result(await client.request('json/schema/modify', {
            schema: HTTP_SCHEMA, action: 1, path: '', key: 'required', content: ['protocolMarker'],
          })),
        };
        afterAdd = await change(client, fileUri, 2, text);
        modifications.delete = result(await client.request('json/schema/modify', {
          schema: HTTP_SCHEMA, action: 0, path: '', key: 'required',
        }));
        afterDelete = await change(client, fileUri, 3, text);
        modifications.deleteAll = result(await client.request('json/schema/modify', {
          schemas: [HTTP_SCHEMA], action: 2,
        }));
        reloadAfterDeleteAll = true;
        afterDeleteAll = await change(client, fileUri, 4, text);
        selectionAfterDeleteAll = result(await client.request('yaml/get/all/jsonSchemas', fileUri));
      }

      return {
        schemaStoreInitialized: storeInitialized,
        uri: fileUri,
        diagnostics,
        appliedSchemas,
        allSchemas,
        modifications,
        afterAdd,
        afterDelete,
        afterDeleteAll,
        selectionAfterDeleteAll,
        contentRequests,
      };
    } finally {
      await client.shutdown();
    }
  },
};

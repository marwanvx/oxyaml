// Category "schema-diagnostics": the diagnostics category on the schemastore test and negative_test files, each
// associated with its schema through yaml.schemas (set full only; other sets have no inputs). Same run() as diagnostics.
import { acceptSchemaStore, schemaStoreRequestHandlers, schemaStoreSettings, schemaStoreSetup } from '../schemastore.mjs';
import diagnostics from './diagnostics.mjs';

export default {
  ...diagnostics,
  name: 'schema-diagnostics',
  accept: acceptSchemaStore,
  settings: schemaStoreSettings,
  requestHandlers: schemaStoreRequestHandlers,
  setup: schemaStoreSetup,
};

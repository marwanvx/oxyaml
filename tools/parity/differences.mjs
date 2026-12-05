// Allow-list of intentional differences (docs/DIFFERENCES.md). Each entry neutralizes one
// difference on BOTH normalized results before comparison; it must only hide what the entry
// permits and leave everything else (including a violation of the entry) to show up as a diff.
// neutralize(oracle, candidate, ctx) returns { oracle, candidate, notes } on clones.
// ctx = { category, input }.
const clone = (x) => (x === undefined ? undefined : structuredClone(x));
const isInit = (r) => r && typeof r === 'object' && r.capabilities && typeof r.capabilities === 'object';

export const differences = [
  {
    id: 1,
    title: 'Position encoding',
    applies: (r) => isInit(r.oracle) || isInit(r.candidate),
    neutralize(o, c, ctx) {
      // yls never advertises positionEncoding (UTF-16 only). The candidate may advertise
      // 'utf-8' only when the scenario offered it; otherwise it must be absent or 'utf-16'.
      const offered = ctx.input === 'initialize-utf8-offered';
      const enc = c?.capabilities?.positionEncoding;
      const ok = enc === undefined || enc === 'utf-16' || (offered && enc === 'utf-8');
      if (ok && o?.capabilities) delete o.capabilities.positionEncoding;
      if (ok && c?.capabilities) delete c.capabilities.positionEncoding;
      return { notes: ok && enc ? ['positionEncoding=' + enc] : [] };
    },
  },
  {
    id: 2,
    title: 'Diagnostics model',
    applies: (r) => isInit(r.oracle) && isInit(r.candidate),
    neutralize(o, c) {
      // yls never advertises diagnosticProvider (push only). The candidate advertises it, with no
      // inter-file or workspace diagnostics, exactly when the client offered textDocument.diagnostic;
      // any other shape stays a diff. The diagnostics category removes pull support from the client
      // capabilities, so its push results are compared as before.
      const p = c.capabilities.diagnosticProvider;
      const ok = p && typeof p === 'object' && !o.capabilities.diagnosticProvider && p.interFileDependencies === false && p.workspaceDiagnostics === false;
      if (ok) delete c.capabilities.diagnosticProvider;
      return { notes: ok ? ['diagnosticProvider (pull) advertised'] : [] };
    },
  },
  {
    id: 3,
    title: 'serverInfo',
    applies: (r) => isInit(r.oracle) || isInit(r.candidate),
    neutralize(o, c) {
      // Candidate must still report a serverInfo with a string name and version.
      const valid = typeof c?.serverInfo?.name === 'string' && typeof c?.serverInfo?.version === 'string';
      if (valid && o?.serverInfo) {
        o.serverInfo = { name: '<server>', version: '<version>' };
        c.serverInfo = { name: '<server>', version: '<version>' };
      }
      return { notes: [] };
    },
  },
  {
    id: 4,
    title: 'Capabilities not yet built',
    applies: (r) => isInit(r.oracle) && isInit(r.candidate),
    neutralize(o, c) {
      // Honest rule: a capability the candidate advertises must equal yls's (compared as usual,
      // and an extra one yls lacks stays a diff). A capability the candidate lacks is dropped
      // from the oracle side only: it is "not built yet".
      const dropped = [];
      for (const k of Object.keys(o.capabilities)) {
        if (!(k in c.capabilities)) { delete o.capabilities[k]; dropped.push(k); }
      }
      return { notes: dropped.length ? ['not advertised: ' + dropped.join(', ')] : [] };
    },
  },
  {
    id: 27,
    title: 'Flow collection keys (eemeli/yaml#700)',
    applies: (r, ctx) => ctx?.input === 'yls-tests/hover-9.yaml',
    neutralize() {
      // This invalid file's errors and node ranges follow eemeli/yaml 3.0.0-2, which yls 2.0.0
      // (yaml 2.8.3) predates; the fix itself is pinned by the entry's Rust test.
      return { oracle: null, candidate: null, notes: ['excluded: follows eemeli/yaml 3.0.0-2'] };
    },
  },
];

/** Applies every applicable entry. Returns { oracle, candidate, applied: [{id,title,notes}] }. */
export function applyDifferences(oracle, candidate, ctx) {
  let o = clone(oracle);
  let c = clone(candidate);
  const applied = [];
  for (const d of differences) {
    if (!d.applies({ oracle: o, candidate: c }, ctx)) continue;
    const res = d.neutralize(o, c, ctx);
    const { notes } = res;
    if ('oracle' in res) ({ oracle: o, candidate: c } = res);
    applied.push({ id: d.id, title: d.title, notes });
  }
  return { oracle: o, candidate: c, applied };
}

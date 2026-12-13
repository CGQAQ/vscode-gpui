// Preserve the original workbench baseline for comparisons across releases.
// Restrict exceptions to individual methods so a future API on the same
// receiver will still show up in the backlog.
export const baselineOnly = new Map([
  ['MainThreadSearch.$handleTelemetry', 'Search telemetry'],
  ['MainThreadMcp.$logMcpAuthSetup', 'MCP authentication telemetry'],
  ['MainThreadRemoteAgentHosts.$registerRemoteAgentHost', 'Built-in Chat agent registration'],
  ['MainThreadRemoteAgentHosts.$unregisterRemoteAgentHost', 'Built-in Chat agent removal'],
]);

export function excluded(actor, method) {
  const name = actor.replace(/^(MainThread|ExtHost)/, '');
  if (name.startsWith('Chat') && name !== 'ChatProvider') return true;
  if (['CodeMapper', 'AgentEditorComments', 'GitHub', 'Telemetry'].includes(name)) return true;
  if (actor === 'MainThreadAuthentication' && method === '$waitForUriHandler') return true;
  return baselineOnly.has(actor + '.' + method);
}

export function baseline(entries) {
  return entries.filter(e => e.side === 'MainContext' &&
    (!e.excluded || baselineOnly.has(e.actor + '.' + e.method)));
}

export function traceSummary(entries, release) {
  const main = entries.filter(e => e.side === 'MainContext' && !e.excluded);
  const host = entries.filter(e => e.side === 'ExtHostContext' && !e.excluded);
  const calls = rows => rows.filter(e => e.reached).length + '/' + rows.length;
  const missing = main.filter(e => !e.registered).length;
  const untraced = main.filter(e => e.registered && !e.reached).length;
  const split = (rows, side) => {
    const ordinary = rows.filter(e => e.integration).length;
    const extra = rows.filter(e => e.contract && !e.integration).length;
    const percent = rows.length ? ' (' + (100 * (ordinary + extra) / rows.length).toFixed(1) + '%)' : '';
    return '| ' + side + ' | ' + ordinary + ' | ' + extra + ' | ' + calls(rows) + percent + ' |';
  };
  const counts = [
    '| RPC receiver | Integration suite | Additional methods via direct client | Total methods reached |',
    '| --- | ---: | ---: | ---: |',
    split(main, 'Workbench'), split(host, 'Extension host'),
  ];
  return 'At **' + release + '**, both suites together called **' + calls(main) +
    ' workbench methods** and ' + calls(host) + ' extension-host methods. That leaves ' +
    missing + ' missing handler' + (missing === 1 ? '' : 's') + ' and ' +
    untraced + ' registered workbench method' + (untraced === 1 ? '' : 's') + ' without a recorded test call.\n\n' +
    counts.join('\n');
}

import assert from 'node:assert/strict';
import test from 'node:test';
import { baseline, excluded, traceSummary } from '../protocol/scope.mjs';

function row(actor, method, registered = false, reached = false) {
  return {
    actor, method, registered, reached, integration: reached, excluded: excluded(actor, method),
    side: actor.startsWith('MainThread') ? 'MainContext' : 'ExtHostContext',
  };
}

test('scope keeps historical Chat and telemetry gaps visible only in the original baseline', () => {
  const exceptions = [
    row('MainThreadSearch', '$handleTelemetry'),
    row('MainThreadMcp', '$logMcpAuthSetup'),
    row('MainThreadRemoteAgentHosts', '$registerRemoteAgentHost'),
    row('MainThreadRemoteAgentHosts', '$unregisterRemoteAgentHost'),
  ];
  const omitted = [
    row('MainThreadAuthentication', '$waitForUriHandler'),
    row('MainThreadTelemetry', '$publicLog'),
    row('MainThreadChatAgents', '$registerAgent'),
  ];
  assert.ok([...exceptions, ...omitted].every(m => m.excluded));
  assert.deepEqual(baseline([...exceptions, ...omitted]), exceptions);
});

test('model, provider, proxy, MCP and remote transport gaps remain measurable', () => {
  const entries = [
    row('MainThreadMcp', '$getTokenFromServerMetadata'),
    row('MainThreadWorkspace', '$lookupAuthorization'),
    row('MainThreadBrowserTunnelProxy', '$openNetworkConnection'),
    row('MainThreadAuthentication', '$showDeviceCodeModal'),
    row('MainThreadManagedSockets', '$registerSocketFactory', true, true),
    row('MainThreadTunnelService', '$hasTunnelProvider', true),
    row('ExtHostChatProvider', '$startChatRequest', true, true),
    row('ExtHostManagedSockets', '$openRemoteSocket', true),
  ];
  assert.ok(entries.every(m => !m.excluded));
  entries.push(row('MainThreadMcp', '$logMcpAuthSetup'), row('MainThreadTelemetry', '$publicLog', true, true));
  assert.equal(baseline(entries).length, 7);
  const trace = traceSummary(entries, '1.2.3');
  assert.match(trace, /1\.2\.3.*1\/6 workbench methods.*1\/2 extension-host methods/);
  assert.match(trace, /4 missing handlers and 1 registered workbench method without/);
  assert.match(traceSummary(entries.slice(0, 1), '1.2.3'), /1 missing handler and 0 registered workbench methods without/);
});

test('RPC contract and integration calls form a union with no double counting', () => {
  const common = row('MainThreadCommands', '$registerCommand', true, true);
  const direct = row('MainThreadPower', '$isPowerSaveBlockerStarted', true, true);
  const hidden = row('MainThreadSearch', '$handleTelemetry', true, true);
  common.contract = direct.contract = true;
  direct.integration = false;
  const trace = traceSummary([common, direct, hidden], '1.2.3');
  assert.ok(trace.includes('| Workbench | 1 | 1 | 2/2 (100.0%) |'));
  assert.match(trace, /0 missing handlers and 0 registered workbench methods without/);
});

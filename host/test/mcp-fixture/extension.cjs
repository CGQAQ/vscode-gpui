const v = require('vscode');
const path = require('node:path');

exports.activate = context => {
  const report = value => v.window.showInformationMessage(JSON.stringify(value));
  const changed = new v.EventEmitter(), accounts = new v.EventEmitter();
  let mode = 'normal', provider, release, observe = false, session;
  const snapshot = () => v.lm.mcpServerDefinitions.map(d => ({
    label: d.label, command: d.command, args: d.args, cwd: d.cwd, env: d.env, url: d.uri?.toString(), headers: d.headers,
  }));
  function stdio(mode) {
    const definition = new v.McpStdioServerDefinition('Fixture MCP', process.execPath,
      [path.join(__dirname, 'server.cjs'), mode], { GPUI_SAMPLE: 'example-hidden' }, '1');
    if (mode === 'outside') definition.cwd = v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, '..');
    if (mode === 'inject') definition.env.NODE_OPTIONS = '--version';
    if (mode === 'folder') definition.args.push('$' + '{workspaceFolder}');
    return definition;
  }
  function install(resolver) {
    provider = v.lm.registerMcpServerDefinitionProvider('fixture.mcp', {
      onDidChangeMcpServerDefinitions: changed.event,
      async provideMcpServerDefinitions(token) {
        if (mode === 'delay') {
          report('pending');
          token.onCancellationRequested(() => report('discarded'));
          await new Promise(resolve => { release = resolve; });
          return [stdio('delay')];
        }
        if (mode.startsWith('https')) {
          const d = new v.McpHttpServerDefinition('Synthetic HTTPS', v.Uri.parse('https://fixture.invalid/' + mode),
            { 'X-Sample': 'example-hidden' });
          if (mode === 'https-auth') d.authentication = { providerId: 'fixture-auth', scopes: ['read'] };
          return [d];
        }
        return [stdio(mode)];
      },
      resolveMcpServerDefinition: resolver ? async (server, token) => {
        if (mode === 'resolving') {
          report('resolving');
          await new Promise(resolve => token.onCancellationRequested(resolve));
          report('cancelled');
        }
        return stdio('resolved');
      } : undefined,
    });
    context.subscriptions.push(provider);
  }
  context.subscriptions.push(changed, accounts,
    v.authentication.registerAuthenticationProvider('fixture-auth', 'Synthetic MCP account', {
      onDidChangeSessions: accounts.event,
      async getSessions() {
        if (session === 'removed') return [];
        return [{ id: session === 'replaced' ? 'replacement' : 'mock',
          account: { id: session === 'account' ? 'other' : 'local', label: 'Fake account' },
          scopes: session === 'scopes' ? ['read', 'write'] : ['read'], accessToken: 'local-example-only' }];
      },
    }),
    v.lm.onDidChangeMcpServerDefinitions(() => { if (observe) report(snapshot()); }),
    v.commands.registerCommand('test.mcp', async (op, next) => {
      if (op === 'observe') { observe = true; return report(snapshot()); }
      if (op === 'dispose') { provider.dispose(); return; }
      if (op === 'change') { mode = next; changed.fire(); return; }
      if (op === 'resolve') { mode = next; provider.dispose(); install(true); return; }
      if (op === 'stall') {
        context.subscriptions.push(v.lm.registerMcpServerDefinitionProvider('fixture.stall', {
          provideMcpServerDefinitions(token) {
            token.onCancellationRequested(() => report('provision cancelled'));
            return new Promise(() => {});
          },
        }));
      }
      if (op === 'release') release();
      if (op === 'session') session = next; // intentionally omit a notification
      if (op === 'request') await v.commands.executeCommand('workbench.mcp.listServer');
      if (op === 'revoke') accounts.fire({ removed: [{ id: 'mock' }], added: [], changed: [] });
      report('done');
    }));
  install(false);
};

// Keep the pinned Code - OSS registration, DTOs and transport implementations.
// Fail the build on upstream changes to review, cancellation or process launch.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

export function mcpAdapters(context) {
  const transport = JSON.stringify(resolve('src/mcp/transport.mjs'));
  function patch(path, imports, replacements) {
    let source = readFileSync(path, 'utf8');
    for (const [find, replacement] of replacements) {
      if (source.split(find).length !== 2) throw new Error('Review pinned MCP adapter: ' + find);
      source = source.replace(find, () => replacement);
    }
    return { loader: 'ts', contents: 'import { ' + imports + ' } from ' + transport + ';\n' + source };
  }
  context.onLoad({ filter: /[\\/]common[\\/]extHostMcp\.ts$/ }, ({ path }) => {
    const update = 'const update = async () => {';
    const provide = 'const list = await provider.provideMcpServerDefinitions(CancellationToken.None);';
    const upsert = 'this._proxy.$upsertMcpCollection(mcp, servers);';
    return patch(path, 'checkedResponse, trackCollection', [
      ['mcpServerDefinitionProviders?.find(m => m.id === id)', 'mcpServerDefinitionProviders?.find(m => m?.id === id)'],
      // A disposed or superseded provider must not republish stale definitions.
      // Bound each provision: the pinned initial wait joins every registration.
      [update, `trackCollection(mcp.id, store);
        let pending: CancellationTokenSource | undefined;
        store.add(toDisposable(() => pending?.dispose(true)));
        ${update}
        if (store.isDisposed) return;
        if (this._unresolvedMcpServers.delete(mcp.id)) this._proxy.$deleteMcpCollection(mcp.id);
        pending?.dispose(true);
        const source = pending = new CancellationTokenSource();
        const deadline = setTimeout(() => source.cancel(), 3000);
        try {`],
      [provide, `const list = await raceCancellationError(Promise.resolve(provider.provideMcpServerDefinitions(source.token)), source.token);
        if (store.isDisposed || pending !== source) return;`],
      [upsert, `${upsert}
        } catch {
          if (!store.isDisposed && pending === source) {
            this._unresolvedMcpServers.delete(mcp.id);
            this._proxy.$deleteMcpCollection(mcp.id);
          }
        } finally {
          clearTimeout(deadline);
          if (pending === source) pending = undefined;
          source.dispose();
        }`],
      ['async $resolveMcpLaunch(collectionId: string, label: string)', 'async $resolveMcpLaunch(collectionId: string, label: string, token = CancellationToken.None)'],
      ['rec.provider.resolveMcpServerDefinition(server, CancellationToken.None)', 'rec.provider.resolveMcpServerDefinition(server, token)'],
      // A 401/403 must not start unapproved metadata discovery on another
      // destination. Only a server's explicitly reviewed provider can sign in.
      ['return fetch(url, init);', 'return fetch(url, init).then(checkedResponse);'],
    ]);
  });
  context.onLoad({ filter: /[\\/]node[\\/]extHostMcpNode\.ts$/ }, ({ path }) => {
    // Use the reviewed absolute executable and literal argument vector. No
    // ambient credentials, implicit shell, PATH search or tilde expansion.
    return patch(path, 'guardStreams', [
      ['this.nodeServers.set(id, connectionManager);', `this.nodeServers.set(id, connectionManager);
        child.once('close', code => {
          if (code !== 0 && !connectionManager.stopped) {
            this.nodeServers.deleteAndDispose(id);
            this._proxy.$onDidChangeState(id, { state: McpConnectionState.Kind.Stopped });
          }
        });`],
      ['const env = { ...process.env };', 'const env: Record<string, string | undefined> = Object.create(null);'],
      [/const \{ executable, args, shell \} = await formatSubprocessArguments\([\s\S]*?\n\s*\);/,
        'const executable = launch.command, args = [...launch.args], shell = false;'],
      [/`Server command line: [^`]+`/, "'Starting the reviewed server.'"],
      ['child.stdout.pipe(new StreamSplitter(\'\\n\'))', "guardStreams(child, onError).pipe(new StreamSplitter('\\n'))"],
      [/child\.stderr\.pipe\(new StreamSplitter[^\n]+/, `child.stderr.once('data', () =>
        this._proxy.$onDidPublishLog(id, LogLevel.Warning, 'Server emitted diagnostics.'));`],
    ]);
  });
}

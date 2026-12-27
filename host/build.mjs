// Bundle both sides of Code - OSS's private RPC protocol from the same release.
import { build } from 'esbuild';
import { mcpAdapters } from './build-mcp.mjs';
import { buildEmmet } from './build-emmet.mjs';
import { buildGit } from './build-git.mjs';
import { buildIcons } from './build-icons.mjs';
import { buildLink } from './build-link.mjs';
import { buildMarkdown } from './build-markdown.mjs';
import { buildNetwork, useNetwork } from './build-network.mjs';
import { buildNotebooks } from './build-notebooks.mjs';
import { buildExtensions } from './build-extensions.mjs';
import { buildSchemas } from './build-schemas.mjs';
import { buildTerminal } from './build-terminal.mjs';
import { buildTextMate } from './build-textmate.mjs';
import { buildTypeScript } from './build-typescript.mjs';
import { countApart } from './build-apart.mjs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { createReadStream, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { archive, root, sha256, source, version } from './code-oss.mjs';
import { unpack } from './unpack.mjs';

process.chdir(import.meta.dirname);

mkdirSync('.cache', { recursive: true });
if (!existsSync(archive)) {
  console.log(`Downloading Code - OSS ${version} from GitHub...`);
  const download = url => execFileSync('curl', ['-fL', '--retry', '3', '-o', archive + '.part', url], { stdio: 'inherit' });
  try { download(`https://api.github.com/repos/microsoft/vscode/tarball/${version}`); } catch {
    // That address counts requests, and computers in the cloud share theirs.
    // It only leads to this one, which has the same file.
    download(`https://codeload.github.com/microsoft/vscode/legacy.tar.gz/refs/tags/${version}`);
  }
}
const input = existsSync(archive) ? archive : archive + '.part';
const digest = createHash('sha256');
for await (const chunk of createReadStream(input)) digest.update(chunk);
if (digest.digest('hex') !== sha256) {
  throw new Error(`Unexpected SHA-256 for ${input}. Verify the Code - OSS release before rebuilding.`);
}
if (input !== archive) renameSync(input, archive);
const marker = source + '/.extracted-with-emmet-' + sha256;
if (!existsSync(marker)) {
  unpack([root + '/src', root + '/extensions/emmet']);
  writeFileSync(marker, '');
}

// Keep the advanced text-diff implementation off the extension event loop
// while still shipping a single self-contained host.
const alias = { vs: resolve(source, 'src/vs') };
const diffWorker = await build({
  entryPoints: ['src/structural-worker.mjs'], bundle: true, write: false, alias,
  platform: 'node', format: 'cjs', target: 'node24',
});
const notebookWorker = await build({
  entryPoints: ['src/notebook-compare-worker.mjs'], bundle: true, write: false, alias,
  platform: 'node', format: 'cjs', target: 'node24',
});
const license = readFileSync('CODE-OSS-LICENSE.txt', 'utf8');
await buildEmmet(source + '/extensions/emmet', license);
await buildTypeScript(license);
await buildMarkdown(license);
buildNetwork();
await buildNotebooks(license);
buildIcons();
await buildExtensions(license);
await buildGit(license);
await buildLink(license);
await buildSchemas();
buildTerminal();
// Extensions look for the name of the application next to its code.
writeFileSync('dist/product.json', JSON.stringify({
  nameShort: 'Code GPUI', nameLong: 'Code GPUI', applicationName: 'code-gpui', urlProtocol: 'code-gpui',
}));
await build({
  // Isolate the loader for tests with the same Code - OSS JSONC and glob
  // implementations. The app only ships the self-contained host.
  entryPoints: ['src/host.mjs', 'src/snippet-files.mjs'],
  outdir: 'dist',
  outExtension: { '.js': '.mjs' },
  bundle: true,
  format: 'esm',
  target: 'node24',
  platform: 'node',
  loader: { '.sh': 'text', '.zsh': 'text' },
  packages: 'external',
  alias,
  tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
  banner: { js: `/* Includes Code - OSS ${version}\n${license}\n*/` },
  define: {
    CODE_OSS_VERSION: JSON.stringify(version),
    STRUCTURAL_DIFF_WORKER: JSON.stringify(diffWorker.outputFiles[0].text),
    NOTEBOOK_COMPARE_WORKER: JSON.stringify(notebookWorker.outputFiles[0].text),
    TEXTMATE_WORKER: JSON.stringify(readFileSync('src/textmate-worker.cjs', 'utf8')),
    WATCHDOG: JSON.stringify(readFileSync('src/watchdog.cjs', 'utf8')),
    TEXTMATE_BUILTINS: JSON.stringify(buildTextMate()),
  },
  logLevel: 'info',
  plugins: [{
    name: 'native-workbench-adapters',
    setup(build) {
      const context = countApart(build);
      mcpAdapters(context);
      useNetwork(build);
      // The snippet suggestions only name these in types and one constant.
      // The original file reads snippets through the browser's services.
      context.onLoad({ filter: /[\\/]snippets[\\/]browser[\\/]snippetsFile\.ts$/ }, () => ({
        contents: 'export class Snippet {}\nexport const SnippetSource = { User: 1, Workspace: 2, Extension: 3 };', loader: 'js',
      }));
      // Let the OS choose the loopback listener in one bind. Avoid the
      // upstream free-port probe and the race between probing and binding.
      context.onLoad({ filter: /[\\/]platform[\\/]tunnel[\\/]node[\\/]tunnelProxy\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const probe = "const port = await findFreePortFaster(0, 2, 1000, '127.0.0.1');";
        if (source.split(probe).length !== 2) throw new Error('Review Code - OSS browser proxy binding');
        return { contents: source.replace(probe, 'const port = 0;'), loader: 'ts' };
      });
      // The desktop AMD loader assumes a VS Code installation layout. Only
      // redirect the two codecs used by the pinned text encoding service.
      context.onResolve({ filter: /\/amdX\.js$/ }, ({ importer }) => {
        if (importer.endsWith('encoding.ts')) return { path: resolve('src/codec-loader.mjs') };
      });
      context.onResolve({ filter: /^\.\/extHostExtensionService\.js$/ }, ({ importer }) => {
        if (importer.endsWith('extHost.node.services.ts')) return { path: resolve('src/browser.mjs') };
      });
      // Forward logs/output channels through RPC in place of Electron's native spdlog addon.
      context.onResolve({ filter: /^\.\/extHostLoggerService\.js$/ }, ({ importer }) => {
        if (importer.endsWith('extHost.node.services.ts')) {
          return { path: resolve(source, 'src/vs/workbench/api/common/extHostLoggerService.ts') };
        }
      });
      // Let extensions feature-detect the absence of a built-in Chat view.
      // The pinned interactive namespace only transfers an active Chat session.
      context.onLoad({ filter: /[\\/]common[\\/]extHost\.api\.impl\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const chat = '\n\t\t\tchat,';
        const interactive = '\n\t\t\tinteractive,';
        if (![chat, interactive].every(name => source.split(name).length === 2)) {
          throw new Error('Review Code - OSS Chat API namespaces');
        }
        // A local host resolves all valid web URLs directly. Preserve a
        // rejection instead of handing a malformed URL back to the caller.
        const fallback = /if \(matchesScheme\(uri, Schemas.http\) \|\| matchesScheme\(uri, Schemas.https\)\) \{\s*return uri;\s*\}/;
        if (!fallback.test(source)) throw new Error('Review Code - OSS asExternalUri fallback');
        const registerTunnel = 'extHostTunnelService.registerTunnelProvider(tunnelProvider, information)';
        if (source.split(registerTunnel).length !== 2) throw new Error('Review Code - OSS tunnel provider identity');
        const registerResolver = 'extensionService.registerRemoteAuthorityResolver(authorityPrefix, resolver)';
        if (source.split(registerResolver).length !== 2) throw new Error('Review Code - OSS resolver identity');
        const search = 'extHostSearch.registerAITextSearchProvider(scheme, provider)';
        if (source.split(search).length !== 2) throw new Error('Review Code - OSS AI text search identity');
        const compute = 'extHostEmbeddings.computeEmbeddings(embeddingsModel, input, token)';
        if (source.split(compute).length !== 3) throw new Error('Review Code - OSS embedding request identity');
        const relatedSignature = 'getRelatedInformation(query: string, types: vscode.RelatedInformationType[])';
        const relatedCall = 'extHostAiRelatedInformation.getRelatedInformation(extension, query, types)';
        if (![relatedSignature, relatedCall].every(marker => source.split(marker).length === 2)) {
          throw new Error('Review Code - OSS related information request cancellation');
        }
        return { loader: 'ts', contents: source.replace(chat, '').replace(interactive, '').replace(fallback, '')
          .replace(registerTunnel, registerTunnel.slice(0, -1) + ', extension.identifier.value)')
          .replace(registerResolver, registerResolver.slice(0, -1) + ', extension.identifier.value)')
          .replace(relatedSignature, relatedSignature.slice(0, -1) + ', token?: vscode.CancellationToken)')
          .replace(relatedCall, relatedCall.slice(0, -1) + ', token)')
          .replace(search, 'extHostSearch.registerAITextSearchProvider(scheme, provider, extension.identifier.value)')
          .replaceAll(compute, 'extHostEmbeddings.computeEmbeddings(embeddingsModel, input, token, extension.identifier.value)') };
      });
      // The upstream host keeps one factory for the lifetime of a remote
      // window. Local connection checks must also release it without waiting
      // for a replacement. A disposed transport must not leak event listeners.
      context.onLoad({ filter: /[\\/]common[\\/]extHostManagedSockets\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const previous = 'socket.dispose();';
        const release = 'socket.actual.end();\n\t\t\tsocket.dispose();';
        const create = 'this._factory = new ManagedSocketFactory(socketFactoryId, makeConnection);';
        const open = 'const socket = await this._factory.makeConnection();';
        const all = 'for (const socket of this._managedRemoteSockets.values()) {';
        if (source.split(previous).length !== 3 || ![create, open, release, all].every(s => source.split(s).length === 2))
          throw new Error('Review Code - OSS managed socket disposal');
        return { loader: 'ts', contents: source
          .replace(previous, 'this.$remoteSocketEnd(socket.socketId);')
          .replace(all, 'if (!this.keepsSockets) ' + all)
          .replace(release, 'try { socket.actual.end(); } finally { socket.dispose(); }')
          .replace(create, 'if (!makeConnection) { this._factory = null; return; }\n' + create)
          .replace(open, 'const factory = this._factory;\n' + open +
            '\nif (this._factory !== factory) { socket.end(); throw new Error("Managed connection expired"); }') };
      });
      // The pinned API uses a display name for approval and closes by
      // mutable host/port alone. Bind both requester and provider callbacks
      // to a single approved lease, including late provider resolutions.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTunnelService\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const open = 'const tunnel = await this._proxy.$openTunnel(forward, extension.displayName);';
        const end = 'async getTunnels():';
        const register = 'registerTunnelProvider(provider: vscode.TunnelProvider, information: vscode.TunnelInformation): Promise<IDisposable> {';
        const publish = 'this._proxy.$setTunnelProvider(tunnelFeatures, true);';
        const invoke = 'const providedPort = this._forwardPortProvider(tunnelOptions, tunnelCreationOptions,);';
        const store = 'if (!this._extensionTunnels.has(tunnelOptions.remoteAddress.host))';
        const closed = 'return this._proxy.$closeTunnel(tunnel.remoteAddress);';
        const dispose = 'await hostMap.get(remote.port)!.tunnel.dispose();';
        const forget = 'hostMap.delete(remote.port);';
        if (![open, end, register, publish, invoke, store, dispose, forget].every(marker => source.split(marker).length === 2)
          || source.split(closed).length !== 3 || source.indexOf(open) > source.indexOf(end)) {
          throw new Error('Review Code - OSS tunnel ownership and lifetime');
        }
        const adapter = JSON.stringify(resolve('src/tunnel-handles.mjs'));
        return { loader: 'ts', contents: 'import { extensionTunnel, isLive } from ' + adapter + ';\n' + source
          .replace(source.slice(source.indexOf(open), source.indexOf(end)),
            'const tunnel = await this._proxy.$openTunnel(forward, extension.identifier.value);\n' +
            'return extensionTunnel(ExtensionTunnel, tunnel, this._proxy);\n}\n')
          .replace(register, register.replace('information: vscode.TunnelInformation', 'information: vscode.TunnelInformation, owner: string'))
          .replace(publish, 'this._proxy.$setTunnelProvider({ ...tunnelFeatures, owner }, true);')
          .replace(invoke, `const lease = tunnelCreationOptions.lease;
            if (!isLive(lease)) return undefined;
            const providedPort = this._forwardPortProvider({ ...tunnelOptions, remoteAddress: { ...tunnelOptions.remoteAddress } }, { elevationRequired: false });`)
          .replace(store, 'if (!isLive(lease)) { await tunnel.dispose(); return undefined; }\n' + store)
          .replace(closed, `const address = tunnelOptions.remoteAddress;
            const map = this._extensionTunnels.get(address.host);
            if (map?.get(address.port)?.tunnel === tunnel) map.delete(address.port);
            return this._proxy.$closeTunnel({ ...address, lease, fromProvider: true });`)
          .replace(dispose, 'const active = hostMap.get(remote.port)!.tunnel;')
          .replace(forget, forget + '\nawait active.dispose();') };
      });
      // The upstream proxy agent's debug output can include credentials,
      // request URLs and headers. Scope the silent logger to this adapter.
      context.onLoad({ filter: /[\\/]api[\\/]node[\\/]proxyResolver\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const start = 'const isRemote = initData.remote.isRemote;';
        const electronFetch = "configProvider.getConfiguration('http').get<boolean>('electronFetch', useElectronFetchDefault)";
        const auth = 'lookupProxyAuthorization: createProxyAuthorizationLookup({';
        const next = 'getProxyURL: () => getExtHostConfigValue';
        const patch = 'const patchedFetch = createPatchedFetch();';
        const fetch = 'const response = await patchedFetch(input, init);';
        const https = 'createHttpPatch(params, https, resolveProxy)';
        if (![start, auth, next, patch, fetch, https].every(key => source.split(key).length === 2) ||
            source.indexOf(auth) >= source.indexOf(next) || source.split(electronFetch).length !== 3) {
          throw new Error('Review Code - OSS network adapter');
        }
        // Never enter the Node Kerberos path or reuse the agent's global
        // Basic credential cache. Require a live request and one real 407.
        const adapter = JSON.stringify(resolve('src/proxy-auth.mjs'));
        // A synced setting cannot enable Electron's transport in Node.
        return { loader: 'ts', contents: "import { NullLogService } from 'vs/platform/log/common/log.js';\n" +
          'import { oneShotProxy, scopedFetch, scopedHttps, bindProxyDispatch } from ' + adapter + ';\n' +
          source.replace(source.slice(source.indexOf(auth), source.indexOf(next)),
            'lookupProxyAuthorization: oneShotProxy(createProxyAuthorizationLookup, extHostWorkspace, extHostLogService),\n')
            .replace(patch, 'const patchedFetch = createPatchedFetch({ interceptors: [bindProxyDispatch] });')
            .replace(fetch, "const response = await scopedFetch(patchedFetch, urlString, input, init, getRequestProperty('signal'), originalFetch);")
            .replace(https, 'scopedHttps(' + https + ')')
            .replace(start, 'extHostLogService = new NullLogService();\n' + start).replaceAll(electronFetch, 'false') };
      });
      // WorkspaceFolder objects are shared with optimistic edits. On denial
      // restore retained references as well as clearing the speculative list.
      // A newer native change can have already superseded the original edit.
      context.onLoad({ filter: /[\\/]common[\\/]extHostWorkspace\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const clone = 'const newWorkspaceFolders = currentWorkspaceFolders.slice(0);';
        const accept = 'this.trySetWorkspaceFolders(newWorkspaceFolders);';
        const reject = 'this._unconfirmedWorkspace = undefined;';
        const find = 'ExtHostWorkspaceImpl.findFolder(previousUnconfirmedWorkspace || previousConfirmedWorkspace, folderUri, extHostFileSystemInfo)';
        const body = source.slice(source.indexOf(clone), source.indexOf(accept) + accept.length);
        if (![clone, accept, find].every(text => source.split(text).length === 2) || body.split(reject).length !== 2) {
          throw new Error('Review Code - OSS workspace folder edit acknowledgement');
        }
        // The pinned match handler drops None (0), and logs opaque values.
        // Preserve that enum member and keep edit session IDs out of logs.
        const identity = "this._logService.info('Provider returned edit session identifier: ', result);";
        const match = "this._logService.info('Provider returned edit session identifier match result: ', result);";
        const empty = 'if (!result) {';
        const will = '$onWillCreateEditSessionIdentity(workspaceFolder: UriComponents, token: CancellationToken, timeout: number): Promise<void> {';
        if (![identity, match, will].every(text => source.split(text).length === 2) ||
            !source.slice(source.indexOf(match) + match.length).trimStart().startsWith(empty)) {
          throw new Error('Review Code - OSS edit session identity callbacks');
        }
        const check = source.slice(source.indexOf(match), source.indexOf(empty, source.indexOf(match)) + empty.length);
        return { loader: 'ts', contents: source
          .replace(identity, '').replace(check, 'if (result == null) {')
          // The RPC transport only recognizes a trailing cancellation token.
          .replace(will, will.replace('timeout: number)', 'timeout: number, remoteToken?: CancellationToken)') +
            '\n token = remoteToken ?? token;')
          .replace(find, find + ' ?? ExtHostWorkspaceImpl.findFolder(previousConfirmedWorkspace, folderUri, extHostFileSystemInfo)')
          .replace(body, body
            .replace(clone, 'const original = currentWorkspaceFolders.map(folder => ({ folder, name: folder.name, index: folder.index }));\n' + clone)
            .replace(reject, 'if (this._unconfirmedWorkspace !== optimistic) return;\n' +
              'for (const { folder, name, index } of original) { folder.name = name; folder.index = index; }\n' + reject)
            .replace(accept, accept + '\nconst optimistic = this._unconfirmedWorkspace;')) };
      });
      // SpeechProvider methods may resolve without a session. The pinned
      // bridge otherwise returns success and leaves the workbench waiting for
      // events that will never arrive. Propagate failures without private text.
      context.onLoad({ filter: /[\\/]common[\\/]extHostSpeech\.ts$/ }, ({ path }) => {
        let source = readFileSync(path, 'utf8');
        for (const name of ['speechToTextSession', 'textToSpeech', 'keywordRecognitionSession']) {
          const guard = 'if (!' + name + (name === 'textToSpeech' ? ' || cts.token.isCancellationRequested' : '') + ') {';
          if (source.split(guard).length !== 2) throw new Error('Review Code - OSS speech session guards');
          source = source.replace(guard, "if (!" + name + ") throw new Error('Speech session unavailable');\n" +
            'if (cts.token.isCancellationRequested) {');
        }
        const say = 'this.synthesizers.get(session)?.synthesize(text);';
        if (source.split(say).length !== 2) throw new Error('Review Code - OSS speech synthesis');
        return { loader: 'ts', contents: source.replace(say, 'await ' + say) };
      });
      // An AI search can disclose the user's query to a third party. The
      // pinned registration omits the owner. Carry the extension identity
      // from the API factory so consent never relies on a provider's label.
      context.onLoad({ filter: /[\\/]common[\\/]extHostSearch\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const register = 'registerAITextSearchProvider(scheme: string, provider: vscode.AITextSearchProvider): IDisposable {';
        const rpc = '$registerAITextSearchProvider(handle, this._transformScheme(scheme))';
        if (source.split(register).length !== 2 || source.split(rpc).length !== 2) {
          throw new Error('Review Code - OSS AI text search registration');
        }
        return { loader: 'ts', contents: source
          .replace(register, register.replace('):', ', owner: string):'))
          .replace(rpc, '$registerAITextSearchProvider(handle, this._transformScheme(scheme), owner)') };
      });
      // These RPCs omit identity. Bind consent to the real extension, pass
      // the declared cancellation token, and distinguish repeated settings
      // queries even when a cancelled provider reports late progress.
      context.onLoad({ filter: /[\\/]common[\\/]extHostAi(RelatedInformation|SettingsSearch)\.ts$/ }, ({ path }) => {
        let source = readFileSync(path, 'utf8');
        const related = path.endsWith('RelatedInformation.ts');
        const edits = related ? [
          ['$registerAiRelatedInformationProvider(handle, type)', '$registerAiRelatedInformationProvider(handle, type, extension.identifier.value)'],
          ['types: RelatedInformationType[])', 'types: RelatedInformationType[], token?: CancellationToken)'],
          ['$getAiRelatedInformation(query, types)', '$getAiRelatedInformation(queryText(query), requestedTypes(types), extension.identifier.value, token)'],
          ['return result;', 'return relatedResults(result);'],
        ] : [
          ['$registerAiSettingsSearchProvider(handle)', '$registerAiSettingsSearchProvider(handle, extension.identifier.value)'],
          ['option: AiSettingsSearchProviderOptions, token:', 'option: AiSettingsSearchProviderOptions, requestId: number, token:'],
          ['this._proxy.$handleSearchResult(handle, AiSettingsSearch.fromSettingsSearchResult(data));',
            'if (token.isCancellationRequested || !this._settingsSearchProviders.has(handle)) return; ' +
            'const result = settingsResult(data, query, option.limit); ' +
            'if (result) this._proxy.$handleSearchResult(handle, AiSettingsSearch.fromSettingsSearchResult(result), requestId);'],
        ];
        for (const [before, after] of edits) {
          if (source.split(before).length !== 2) throw new Error('Review Code - OSS settings and related provider adapters');
          source = source.replace(before, after);
        }
        const adapter = JSON.stringify(resolve('src/related-data.mjs'));
        return { loader: 'ts', contents: 'import { queryText, requestedTypes, relatedResults, settingsResult } from ' + adapter + ';\n' + source };
      });
      // Pinned embedding RPCs omit both extension identities. Bind the
      // prompt to the actual requester and provider. Check the size of text
      // and vectors before serialization. Keep the cancellation token last.
      context.onLoad({ filter: /[\\/]common[\\/]extHostEmbedding(Vector)?\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const legacy = path.endsWith('EmbeddingVector.ts');
        const register = legacy ? '$registerAiEmbeddingVectorProvider(model, handle)' : '$registerEmbeddingProvider(handle, embeddingsModel)';
        const allocate = legacy ? 'const handle = this._nextHandle;' : 'const handle = this._handlePool++;';
        const reply = 'return result;';
        const compute = 'this._proxy.$computeEmbeddings(embeddingsModel, input, token)';
        const signature = 'input: string | string[], token?: vscode.CancellationToken)';
        if (![register, allocate, ...(legacy ? [] : [compute, signature])].every(marker => source.split(marker).length === 2)
            || source.split(reply).length !== (legacy ? 2 : 3)) {
          throw new Error('Review Code - OSS embedding provider adapters');
        }
        const adapter = JSON.stringify(resolve('src/embedding-data.mjs'));
        const index = source.lastIndexOf(reply);
        const checked = source.slice(0, index) + (legacy
          ? 'return embeddingResult(result, strings.length, true);'
          : 'return embeddingResult(result, input.length, false);') + source.slice(index + reply.length);
        return { loader: 'ts', contents: `import { embeddingInput, embeddingModel, embeddingResult } from ${adapter};\n` +
          checked.replace(allocate, (legacy ? 'embeddingModel(model);' : 'embeddingModel(embeddingsModel);') + allocate)
            .replace(register, register.slice(0, -1) + (legacy ? ', extension.identifier.value)' : ', _extension.identifier.value)'))
            .replace(signature, signature.slice(0, -1) + ', requester?: string)')
            .replace(compute, 'this._proxy.$computeEmbeddings(embeddingModel(embeddingsModel), embeddingInput(input).texts, requester, token)') };
      });
      // The tool registration RPC only identifies a tool by name. Keep a
      // duplicate from replacing its callback, and bind consent to the exact
      // registration that prepared a request, even across dispose/register.
      context.onLoad({ filter: /[\\/]common[\\/]extHostLanguageModelTools\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const set = 'this._registeredTools.set(id, { extension, tool });';
        const register = "this._proxy.$registerTool(id, typeof tool.handleToolStream === 'function')";
        const define = "this._proxy.$registerToolWithDefinition(extension.identifier, dto, typeof tool.handleToolStream === 'function')";
        const prepare = 'const options: vscode.LanguageModelToolInvocationPrepareOptions<any> = {';
        const lookup = 'const item = this._registeredTools.get(dto.toolId);';
        const request = 'const result = await this._proxy.$invokeTool({';
        const counter = 'this._tokenCountFuncs.get(dto.callId) ||';
        if (source.split(set).length !== 3 || ![register, define, lookup, prepare, request, counter].every(text => source.split(text).length === 2)) {
          throw new Error('Review Code - OSS language model tool registration');
        }
        return { loader: 'ts', contents: source
          .replace(set, "if (!extension.contributes?.languageModelTools?.some(t => t?.name === id)) throw new Error('Tool not contributed: ' + id);\n" + set)
          .replaceAll(set, "if (this._registeredTools.has(id)) throw new Error('Tool already registered: ' + id);\n" +
            'const registration = generateUuid(); this._registeredTools.set(id, { extension, tool, registration });')
          .replace(request, request + ' requester: extension.identifier.value,')
          // The same-host fast path gives a tool the caller's raw callback
          // indefinitely. Other extensions get the invocation-scoped proxy.
          .replace(counter, '(dto.requester?.toLowerCase() === item.extension.identifier.value.toLowerCase() && this._tokenCountFuncs.get(dto.callId)) ||')
          .replace(register, 'this._proxy.$registerTool(id, extension.identifier, registration)')
          .replace(define, 'this._proxy.$registerToolWithDefinition(extension.identifier, dto, registration)')
          .replace(prepare, 'if (item.registration !== context.registration) throw new CancellationError();\n' + prepare)
          .replace(lookup, lookup + '\nif (item?.registration !== dto.registration) throw new CancellationError();') };
      });
      // A cancelled provider can still resolve after the next page has
      // reused a handle. Never let a late result replace a cached API item.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTimeline\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const check = 'if (this._disposed || result === undefined || result === null)';
        if (!source.includes(check)) throw new Error('Review Code - OSS Timeline provider cancellation');
        return { loader: 'ts', contents: source.replace(check, 'if (token.isCancellationRequested || this._disposed || result == null)') };
      });
      // A direct CustomExecution has no provider to query on rerun. Its DTO
      // omits the callback, so two distinct launches can have identical DTOs.
      // Bind approvals and closures to unique execution IDs, including when
      // the native task history requests a replay of one specific launch.
      context.onLoad({ filter: /[\\/]node[\\/]extHostTask\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const header = 'export class ExtHostTask extends ExtHostTaskBase {';
        const handle = 'this._proxy.$executeTask(handleDto)';
        const direct = 'this._proxy.$executeTask(dto)';
        const start = source.indexOf('// If this task is a custom execution');
        const end = source.indexOf(direct, start);
        const before = source.slice(start, end);
        if (!source.includes(header) || !source.includes(handle) || start < 0 || end < 0 ||
            !before.includes('await this.addCustomExecution(dto, task);') ||
            !before.includes('this._proxy.$getTaskExecution(dto)')) {
          throw new Error('Review Code - OSS task execution identities');
        }
        return { loader: 'ts', contents: source
          .replace(handle, 'this._proxy.$executeTask(handleDto, executionDTO.id)')
          .replace(before + direct, `const callback = CustomExecutionDTO.is(dto.execution) ? task.execution : undefined;
            const launch = await this._proxy.$getTaskExecution(dto);
            const execution = await this.getTaskExecution(launch, task);
            if (callback) this._activeCustomExecutions2.set(launch.id, callback);
            this._proxy.$executeTask(dto, launch.id)`)
          .replace(header, `${header}
            private readonly recentCallbacks = new Map<string, types.CustomExecution>();
            public override $onWillStartTask(taskId: string, startId = taskId): void {
              if (taskId.startsWith('gpui-replay:')) {
                const callback = this.recentCallbacks.get(taskId);
                if (!callback) throw new Error('Custom task is no longer available');
                this._activeCustomExecutions2.set(startId, callback);
                taskId = startId;
              }
              super.$onWillStartTask(taskId, startId);
            }
            public override async $OnDidEndTask(execution: tasks.ITaskExecutionDTO, startId?: string) {
              const callback = this._activeCustomExecutions2.get(execution.id);
              const id = execution.task?._id;
              if (callback && (!id || id.startsWith('gpui-replay:'))) {
                this.recentCallbacks.set('gpui-replay:' + execution.id, callback);
                if (this.recentCallbacks.size > 32) this.recentCallbacks.delete(this.recentCallbacks.keys().next().value);
              }
              return super.$OnDidEndTask(execution, startId);
            }`) };
      });
      // The pinned debug service swaps the condition arguments on creation
      // and omits data points from changes. Keep extension objects in sync
      // with the native editor without modifying the cached upstream source.
      context.onLoad({ filter: /[\\/]common[\\/]extHostDebugService\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const create = 'bpd.canPersist, bpd.enabled, bpd.hitCondition, bpd.condition';
        const edit = "if (bp instanceof FunctionBreakpoint && bpd.type === 'function') {";
        if (!source.includes(create) || !source.includes(edit)) throw new Error('Review Code - OSS data breakpoint support');
        return { loader: 'ts', contents: source
          .replace(create, 'bpd.canPersist, bpd.enabled, bpd.condition, bpd.hitCondition')
          .replace(edit, `if (bp instanceof DataBreakpoint && bpd.type === 'data') {
            Object.assign(bp, { enabled: bpd.enabled, condition: bpd.condition, hitCondition: bpd.hitCondition });
          } else ${edit}`) };
      });
      // Preserve shouldExecute and language model text audiences as supplied
      // by extensions. The pinned constructors drop both values.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTypes\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const ctor = 'constructor(terminalCommand: string) {';
        const audience = '\n\t\taudience = audience;';
        if (!source.includes(ctor)) throw new Error('Review Code - OSS terminal quick fix constructor');
        if (source.split(audience).length !== 2) throw new Error('Review Code - OSS language model text audience');
        return { loader: 'ts', contents: source
          .replace(ctor, 'constructor(terminalCommand: string, public shouldExecute?: boolean) {')
          .replace(audience, '\n\t\tthis.audience = audience;') };
      });
      // The workbench only sends the output of commands while somebody can read it.
      context.onLoad({ filter: /[\\/]extHostTerminalShellIntegration\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const starts = 'this._register(new Emitter<vscode.TerminalShellExecutionStartEvent>())';
        if (source.split(starts).length !== 2) throw new Error('Review Code - OSS terminal shell events');
        return { loader: 'ts', contents: source.replace(starts, starts.replace('()', `({
          onWillAddFirstListener: () => this._proxy.$startHearingShells(),
          onDidRemoveLastListener: () => this._proxy.$stopHearingShells(),
        })`)) };
      });
      // Upstream makes a fresh uncancellable token and replaces a single global
      // command store on every result. Keep each provider's opaque command
      // arguments alive until that provider or its terminal releases them.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTerminalService\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const imports = 'Disposable, MutableDisposable }';
        const cache = 'private readonly _lastQuickFixCommands: MutableDisposable<IDisposable> = this._register(new MutableDisposable());';
        const signature = '$provideTerminalQuickFixes(id: string, matchResult: TerminalCommandMatchResultDto)';
        const token = 'const token = new CancellationTokenSource().token;';
        const result = 'const quickFixes = await provider.provideTerminalQuickFixes(matchResult, token);';
        const save = 'this._lastQuickFixCommands.value = store;';
        // Forward the RPC cancellation token to the provider. Upstream creates
        // an unrelated token in the method and never signals it.
        const completion = '$provideTerminalCompletions(id: string, options: ITerminalCompletionContextDto)';
        const offset = source.indexOf(completion);
        const body = source.slice(offset, source.indexOf('public $acceptTerminalShellType', offset));
        if (offset === -1 || !body.includes(token)) throw new Error('Review Code - OSS terminal completion cancellation');
        const start = source.indexOf(signature);
        const method = source.slice(start, source.indexOf('public async $createContributedProfileTerminal', start));
        if (!source.includes(imports) || !source.includes(cache) || ![signature, token, result, save].every(part => method.includes(part))) {
          throw new Error('Review Code - OSS terminal quick fix lifetime');
        }
        const shells = JSON.stringify(resolve('src/shell-completions.mjs'));
        return { loader: 'ts', contents: `import { shellCompletions } from ${shells};\n` + source
          .replace(body, body.replace(completion, '$provideTerminalCompletions(id, options, token)').replace(token, '') +
            `public $provideShellCompletions(id, options, shell, token) {
              return shellCompletions(this, this._completionProviders.get(id), options, shell, token);
            }
            `)
          .replace(imports, 'Disposable, DisposableMap }')
          .replace(cache, `private readonly _quickFixCommands = this._register(new DisposableMap());
            public $releaseTerminalQuickFixes(handle: number) { this._quickFixCommands.deleteAndDispose(handle); }`)
          .replace(method, method
            .replace(signature, '$provideTerminalQuickFixes(id, matchResult, handle, token)')
            .replace(token, '')
            .replace(result, `const unpack = ({ captures, index, groups }, input) =>
                Object.assign(captures.map(value => value ?? undefined), { index, groups, input });
              matchResult.commandLineMatch = unpack(matchResult.commandLineMatch, matchResult.commandLine);
              const output = matchResult.outputMatch;
              output.regexMatch = unpack(output.regexMatch, output.outputLines.join('\\n'));
              ${result}
              if (token.isCancellationRequested || this._quickFixProviders.get(id) !== provider) return;`)
            .replace(save, 'this._quickFixCommands.set(handle, store);')) };
      });
      // A folder such as `C:\\code` of another computer needs a slash in front.
      context.onLoad({ filter: /[\\/]browser[\\/]terminalCompletionService\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8'), from = 'return cwd.with({ path: absolutePath });';
        if (source.split(from).length !== 2) throw new Error('Review Code - OSS terminal suggestions for other computers');
        return { loader: 'ts', contents: source.replace(from, () =>
          `return cwd.with({ path: /^[a-z]:/i.test(absolutePath) ? '/' + absolutePath.replaceAll('\\\\', '/') : absolutePath });`) };
      });
      // Guard the local model table before a different extension can replace it.
      context.onLoad({ filter: /[\\/]common[\\/]extHostLanguageModels\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const register = 'this._languageModelProviders.set(vendor, { extension: extension, provider });';
        const allocate = 'const requestId = (Math.random() * 1e6) | 0;';
        const cancel = 'this._pendingCancelCTS.get(requestId)?.cancel();';
        const start = 'const modelInformation: vscode.LanguageModelChatInformation[] =';
        const end = 'return modelMetadataAndIdentifier;';
        const populate = 'await this._fakeAuthPopulate(model.metadata);';
        const authorize = 'const success = await this._getAuthAccess(extension, { identifier: metadata.extension, displayName: metadata.auth.providerLabel }, options.justification, false);';
        const granted = 'if (!success || !this._modelAccessList.get(from)?.has(metadata.extension))';
        const count = 'return that._computeTokenLength(modelId, text, token ?? CancellationToken.None);';
        const access = 'createLanguageModelAccessInformation(from: Readonly<IExtensionDescription>): vscode.LanguageModelAccessInformation {';
        const ignore = 'fileIsIgnored(extension: IExtensionDescription, uri: vscode.Uri, token: vscode.CancellationToken = CancellationToken.None)';
        if (![register, allocate, cancel, start, end, populate, authorize, granted, count, access, ignore].every(part => source.split(part).length === 2)
          || source.indexOf(access) > source.indexOf(ignore)) {
          throw new Error('Review Code - OSS language model registration and request lifecycle');
        }
        const adapter = JSON.stringify(resolve('src/model-vendors.mjs'));
        // Use local, session-scoped permission state for guarded providers.
        // The pinned canSendRequest stub otherwise returns true unconditionally.
        const permissions = JSON.stringify(resolve('src/model-access.mjs'));
        return { loader: 'ts', contents: 'import { ownsModelVendor } from ' + adapter + ';\n' +
          'import { modelAccess } from ' + permissions + ';\n' +
          source.replace(source.slice(source.indexOf(access), source.indexOf(ignore)),
            access + ' return modelAccess.information(from.identifier, this.onDidChangeProviders); }\n')
            .replace(populate, '')
            .replace(authorize, 'const success = await modelAccess.request(from, languageModelId, options.justification, token);')
            .replace(granted, 'if (!success)')
            .replace(count, `return modelAccess.request(extension.identifier, modelId, undefined, token).then(allowed => {
              if (!allowed || !modelAccess.check(extension.identifier, modelId)) throw extHostTypes.LanguageModelError.NoPermissions();
              // Bind another extension's count to the approved model's lifetime.
              // The pinned $provideTokenLength handles strings only. Preserve
              // rich messages and their binary parts in the native API objects.
              if (typeof text === 'string' && !ExtensionIdentifier.equals(extension.identifier, model.metadata.extension)) {
                return that._proxy.$countTokens(modelId, text, token ?? CancellationToken.None);
              }
              return modelAccess.countTokens(modelId, token, linked => that._computeTokenLength(modelId, text, linked));
            });`)
            .replace(register, 'if (!ownsModelVendor(vendor, extension.identifier.value) || this._languageModelProviders.has(vendor)) return toDisposable(() => {});\n' + register)
            // Invalidate the local handles used by countTokens on failed discovery too.
            .replace(start, 'try { ' + start)
            .replace(end, end + `} catch (error) {
              if (this._languageModelProviders.get(vendor) === data) {
                for (const [key, value] of this._localModels) {
                  if (value.metadata.vendor === vendor && value.group === options.group) this._localModels.delete(key);
                }
              }
              throw error;
            }`)
            .replace(allocate, 'const requestId = ExtHostLanguageModels._idPool++;')
            .replace(cancel, cancel + '\nthis._pendingCancelCTS.deleteAndDispose(requestId);') };
      });
      // Persist an opaque backup ID before Code - OSS retires its predecessor.
      // An abandoned connection is ambiguous: leave both provider copies intact.
      context.onLoad({ filter: /[\\/]common[\\/]extHostCustomEditors\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const update = 'entry.updateBackup(backup);';
        const create = 'const backup = await provider.backupCustomDocument';
        const dest = 'destination: entry.getNewBackupUri()';
        if (![update, create, dest].every(part => source.includes(part))) throw new Error('Review Code - OSS custom document backups');
        const adapter = JSON.stringify(resolve('src/custom-backups.mjs'));
        return { loader: 'ts', contents: `import { checkpointCustomBackup } from ${adapter};\n` +
          source.replace(create, 'const destination = entry.getNewBackupUri(); ' + create)
          .replace(dest, 'destination')
          .replace(update, `if (!await checkpointCustomBackup(entry.document.uri, viewType, backup.id, destination, () => entry.disposeBackup())) {
            backup.delete();
            throw new CancellationError();
          }
          ${update}`) };
      });
      // NotebookEdit.updateNotebookMetadata replaces the complete object.
      // The pinned RPC receiver merges it, keeping keys the edit removed.
      context.onLoad({ filter: /[\\/]common[\\/]extHostNotebookDocument\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const update = 'this.acceptDocumentPropertiesChanged({ metadata: newMetadata });';
        if (!source.includes(update)) throw new Error('Review Code - OSS notebook metadata updates');
        return { loader: 'ts', contents: source.replace(update,
          'if (newMetadata) this._metadata = Object.freeze({ ...newMetadata });') };
      });
      // Upstream registers serializers by view type alone. Carry the owning
      // extension across RPC and check it again at invocation, in case the
      // registration changed while the call was queued. Keep arbitrary JSON
      // out of the protocol's special URI/buffer object revival.
      context.onLoad({ filter: /[\\/]common[\\/]extHostWebviewPanels\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const register = 'this._proxy.$registerSerializer(viewType, {';
        const lookup = 'const { serializer, extension } = entry;';
        const restore = 'await serializer.deserializeWebviewPanel(revivedPanel, initData.state);';
        if (![register, lookup, restore].every(part => source.includes(part))) throw new Error('Review Code - OSS webview serializers');
        return { loader: 'ts', contents: source
          .replace(register, register + ' owner: extension.identifier.value.toLowerCase(),')
          .replace(lookup, lookup + " if (initData.owner !== extension.identifier.value.toLowerCase()) throw new Error('Webview serializer owner changed');")
          .replace(restore, 'await serializer.deserializeWebviewPanel(revivedPanel, initData.state == null ? undefined : JSON.parse(initData.state));') };
      });
      // Route local files through the native webview's protocol handler.
      context.onResolve({ filter: /\/contrib\/webview\/common\/webview\.js$/ },
        () => ({ path: resolve('src/webview-uri.mjs') }));
    },
  }],
});

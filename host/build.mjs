// Bundle both sides of Code - OSS's private RPC protocol from the same release.
import { build } from 'esbuild';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { createReadStream, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

process.chdir(import.meta.dirname);
const version = '1.150.0';
const root = 'microsoft-vscode-c1c08d4';
const source = '.cache/' + root;
const archive = `.cache/code-oss-${version}.tgz`;
const sha256 = '4b3d1e33a005a1d42d5006fc468728546ad4fb707699e026157aa1722b1a42af';

mkdirSync('.cache', { recursive: true });
if (!existsSync(archive)) {
  const url = `https://api.github.com/repos/microsoft/vscode/tarball/${version}`;
  console.log(`Downloading Code - OSS ${version} from GitHub...`);
  execFileSync('curl', ['-fL', '--retry', '3', '-o', archive + '.part', url], { stdio: 'inherit' });
}
const input = existsSync(archive) ? archive : archive + '.part';
const digest = createHash('sha256');
for await (const chunk of createReadStream(input)) digest.update(chunk);
if (digest.digest('hex') !== sha256) {
  throw new Error(`Unexpected SHA-256 for ${input}. Verify the Code - OSS release before rebuilding.`);
}
if (input !== archive) renameSync(input, archive);
const marker = source + '/.extracted-' + sha256;
if (!existsSync(marker)) {
  // Windows bsdtar otherwise decodes UTF-8 archive names with the system code page.
  const utf8 = process.platform === 'win32' && execFileSync('tar', ['--version'], { encoding: 'utf8' }).startsWith('bsdtar')
    ? ['--options', 'hdrcharset=UTF-8'] : [];
  execFileSync('tar', ['xzf', archive, ...utf8, '-C', '.cache', root + '/src'], { stdio: 'inherit' });
  writeFileSync(marker, '');
}

// Keep the advanced text-diff implementation off the extension event loop
// while still shipping a single self-contained host.
const alias = { vs: resolve(source, 'src/vs') };
const diffWorker = await build({
  entryPoints: ['src/structural-worker.mjs'], bundle: true, write: false, alias,
  platform: 'node', format: 'cjs', target: 'node24',
});
const license = readFileSync('CODE-OSS-LICENSE.txt', 'utf8');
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
  define: { CODE_OSS_VERSION: JSON.stringify(version), STRUCTURAL_DIFF_WORKER: JSON.stringify(diffWorker.outputFiles[0].text) },
  logLevel: 'info',
  plugins: [{
    name: 'native-workbench-adapters',
    setup(context) {
      context.onResolve({ filter: /^\.\/extHostExtensionService\.js$/ }, ({ importer }) => {
        if (importer.endsWith('extHost.node.services.ts')) return { path: resolve('src/browser.mjs') };
      });
      // Forward logs/output channels through RPC in place of Electron's native spdlog addon.
      context.onResolve({ filter: /^\.\/extHostLoggerService\.js$/ }, ({ importer }) => {
        if (importer.endsWith('extHost.node.services.ts')) {
          return { path: resolve(source, 'src/vs/workbench/api/common/extHostLoggerService.ts') };
        }
      });
      // A cancelled provider can still resolve after the next page has
      // reused a handle. Never let a late result replace a cached API item.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTimeline\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const check = 'if (this._disposed || result === undefined || result === null)';
        if (!source.includes(check)) throw new Error('Review Code - OSS Timeline provider cancellation');
        return { loader: 'ts', contents: source.replace(check, 'if (token.isCancellationRequested || this._disposed || result == null)') };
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
      // The pinned proposal declares shouldExecute, but its constructor drops
      // the argument. Default to insertion unless the caller requests a run.
      context.onLoad({ filter: /[\\/]common[\\/]extHostTypes\.ts$/ }, ({ path }) => {
        const source = readFileSync(path, 'utf8');
        const ctor = 'constructor(terminalCommand: string) {';
        if (!source.includes(ctor)) throw new Error('Review Code - OSS terminal quick fix constructor');
        return { loader: 'ts', contents: source.replace(ctor,
          'constructor(terminalCommand: string, public shouldExecute?: boolean) {') };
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
        const start = source.indexOf(signature);
        const method = source.slice(start, source.indexOf('public async $createContributedProfileTerminal', start));
        if (!source.includes(imports) || !source.includes(cache) || ![signature, token, result, save].every(part => method.includes(part))) {
          throw new Error('Review Code - OSS terminal quick fix lifetime');
        }
        return { loader: 'ts', contents: source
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

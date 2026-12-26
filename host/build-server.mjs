// Bundle the server that VS Code runs on other computers, for tests of remote
// folders. It comes from the same verified archive as the extension host, and
// never into the package of the app: its terminals are pipes, it has another
// ripgrep and no web page, and works only on this computer.
//
//   node build-server.mjs            builds it and prints its folder
//   node build-server.mjs --start    also starts it, until Ctrl+C
import { build } from 'esbuild';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { root, sha256, source, version } from './code-oss.mjs';
import { change } from './build-extensions.mjs';
import { read } from './unpack.mjs';

const here = import.meta.dirname;
const sources = join(here, source, 'src');

// Packages that are not in node_modules.
const standIns = {
  cookie: 'cookie.mjs',
  '@parcel/watcher': 'parcel-watcher.mjs',
  '@vscode/deviceid': 'machine-id.mjs',
  '@vscode/ripgrep-universal': 'ripgrep.mjs',
  '@vscode/spdlog': 'spdlog.mjs',
  '@vscode/windows-process-tree': 'process-tree.mjs',
  '@vscode/windows-registry': 'machine-id.mjs',
  '@xterm/addon-serialize': 'xterm.mjs',
  '@xterm/addon-unicode11': 'xterm.mjs',
  '@xterm/headless': 'xterm.mjs',
  'node-pty': 'node-pty.mjs',
  yauzl: 'yauzl.mjs',
};

// The server looks for these files itself.
const entries = ['server-main', 'bootstrap-fork', 'vs/workbench/api/node/extensionHostProcess',
  'vs/platform/files/node/watcher/watcherMain', 'vs/platform/terminal/node/ptyHostMain'];
const scripts = ['vs/base/node/cpuUsage.sh', 'vs/base/node/ps.sh', 'vs/base/node/terminateProcess.sh'];
const shells = 'vs/workbench/contrib/terminal/common/scripts';

// Agents and telemetry. The changes below make sure that nothing calls them.
const without = /\/(serverAgentHostManager|serverAgentHostEnvironment|nodeAgentHostStarter|localAgentHostMetadata|sshRemoteAgentHostHelpers|copilotSandboxCertificateCli|1dsAppender)\.js$/;
const leaveOut = { name: 'leave-out', setup(context) {
  context.onResolve({ filter: without }, ({ path }) => ({ path, namespace: 'left-out' }));
  context.onLoad({ filter: /./, namespace: 'left-out' }, () => ({ contents: 'module.exports = {};', loader: 'js' }));
} };

// Its ripgrep is a script.
const asScript = args => [`cp.spawn(resolvedRgDiskPath, ${args}, { cwd })`, `cp.spawn(process.execPath, [resolvedRgDiskPath, ...${args}], { cwd })`];
const changes = {
  'server-main.ts': [
    // Certificates for agents.
    ['if (parsedArgs[\'agent-host-ca\'] !== undefined) {', 'if (false) {'],
  ],
  'vs/server/node/server.main.ts': [
    // A test can give it extensions that a released server brings along.
    ['const BUILTIN_EXTENSIONS_FOLDER_PATH = join(APP_ROOT, \'extensions\');',
      'const BUILTIN_EXTENSIONS_FOLDER_PATH = [join(REMOTE_DATA_FOLDER, \'builtin\'), join(APP_ROOT, \'extensions\')].find(path => fs.existsSync(path))!;'],
  ],
  'vs/server/node/serverServices.ts': [
    ['const githubEnvironment = readGithubEnvironmentOptions(process.env);', 'const githubEnvironment = undefined;'],
    ['\tif (spawnAgentHost) {', '\tif (true) {\n\t\tsocketServer.registerChannel(AgentHostIpcChannels.RemoteProxy, new UnavailableAgentHostChannel<RemoteAgentConnectionContext>());\n\t} else if (spawnAgentHost) {'],
    ['\tif (supportsTelemetry(productService, environmentService)) {', '\tif (false) {'],
  ],
  'vs/server/node/remoteExtensionHostAgentServer.ts': [
    ['const hasWebClient = fs.existsSync(FileAccess.asFileUri(`vs/code/browser/workbench/workbench.html`).fsPath);', 'const hasWebClient = false;'],
  ],
  'vs/workbench/services/search/node/ripgrepFileSearch.ts': [asScript('rgArgs.args')],
  'vs/workbench/services/search/node/ripgrepTextSearchEngine.ts': [asScript('rgArgs')],
};

// The client would keep the program of a test alive with these.
const clientChanges = {
  'vs/base/parts/ipc/common/ipc.net.ts': [
    ['\t\t\tthis.lastRuns[0] = Date.now();\n\t\t}, 1000);', '\t\t\tthis.lastRuns[0] = Date.now();\n\t\t}, 1000).unref();'],
  ],
  'vs/platform/remote/common/remoteAgentConnection.ts': [
    ['setTimeout(() => source.cancel(), millis);', 'setTimeout(() => source.cancel(), millis).unref();'],
  ],
};

/** What the bundle is made of. Another version gets a folder of its own. */
function stamp() {
  const hash = createHash('sha256').update(sha256);
  for (const file of ['build-server.mjs', 'test/remote-client.mjs', ...['connection', 'handles', 'host', 'there', 'upgrade'].map(name => `src/remote/${name}.mjs`),
    'src/apart/patience.mjs', 'src/apart/role.mjs', 'stand-ins/rg.mjs', ...new Set(Object.values(standIns)).values().map(f => 'stand-ins/' + f)])
    hash.update(readFileSync(join(here, file)));
  return hash.digest('hex').slice(0, 16);
}

async function bundle(folder) {
  const options = {
    bundle: true, platform: 'node', format: 'esm', target: 'node24', outdir: join(folder, 'out'), logLevel: 'warning',
    tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
    alias: { vs: join(sources, 'vs'), ...Object.fromEntries(Object.entries(standIns).map(([name, file]) => [name, resolve(here, 'stand-ins', file)])) },
    // Node finds the others in the node_modules above this folder.
    packages: 'external',
  };
  await Promise.all([
    build({ ...options, entryPoints: entries.map(name => join(sources, name + '.ts')), outbase: sources, plugins: [leaveOut, change(changes)] }),
    build({ ...options, entryPoints: { client: join(here, 'test/remote-client.mjs') }, plugins: [change(clientChanges)] }),
    build({ ...options, entryPoints: { rg: join(here, 'stand-ins/rg.mjs') } }),
  ]);
  for (const script of scripts) cpSync(join(sources, script), join(folder, 'out', script));
  cpSync(join(sources, shells), join(folder, 'out', shells), { recursive: true });
  const write = (name, value) => writeFileSync(join(folder, name), JSON.stringify(value));
  write('package.json', { name: 'code-gpui-test-server', type: 'module', version });
  // Like an official build, this one names its commit.
  write('product.json', { ...JSON.parse(read(root + '/product.json')), nameShort: 'Test Server', nameLong: 'Test Server',
    version, commit: root.split('-').at(-1) });
  // It ends an extension host that hangs when its server is gone.
  const watchdog = join(folder, 'node_modules/@vscode/native-watchdog');
  mkdirSync(watchdog, { recursive: true });
  writeFileSync(join(watchdog, 'index.js'), 'exports.start = () => {};');
  // The texts are in the code.
  write('out/nls.messages.json', []);
  mkdirSync(join(folder, 'extensions'));
}

/** Build the server unless it is there. Several tests may do so at once. */
export async function buildServer() {
  const cache = join(here, '.cache'), name = 'test-server-' + stamp(), folder = join(cache, name);
  if (existsSync(folder)) return folder;
  const part = mkdtempSync(join(cache, 'part-'));
  try {
    await bundle(part);
    try { renameSync(part, folder); } catch (error) { if (!existsSync(folder)) throw error; }
  } finally { rmSync(part, { recursive: true, force: true }); }
  for (const old of readdirSync(cache)) if (old.startsWith('test-server-') && old !== name) {
    // Another test may still run it.
    try { rmSync(join(cache, old), { recursive: true }); } catch { /* The next build tries again. */ }
  }
  return folder;
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  const folder = await buildServer();
  console.log(folder);
  if (process.argv.includes('--start')) {
    const { default: { startServer } } = await import('./test/remote-fixture/server.cjs');
    const dir = mkdtempSync(join(tmpdir(), 'code-gpui-server-'));
    const { host, port, token, files, stop } = await startServer({ server: folder, dir });
    console.log(`Address ${host}:${port}\nToken ${token}\nFolder ${files}`);
    process.once('SIGINT', async () => {
      await stop();
      rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
    });
  }
}

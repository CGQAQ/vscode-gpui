// Build the native editor and pinned host first. Packaging takes packages from
// the npm and Cargo caches, and downloads those that are missing. The lock files
// have their checksums. The target needs no system runtime.
import { execFileSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { checkPE, programs, publish, seal, search, verify } from './windows-bundle.mjs';
import { copyAsset, hostFiles, stageResources } from './package-resources.mjs';

const repo = resolve(import.meta.dirname, '..');
const dist = join(repo, 'dist');
const usage = 'Usage: node scripts/package-windows.mjs [--debug | --verify]';
const targets = { x64: 'x86_64-pc-windows-msvc', arm64: 'aarch64-pc-windows-msvc' };

function run(file, args, options = {}) {
  return execFileSync(file, args, { cwd: repo, windowsHide: true, encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024, ...options });
}

function checkRuntime(root, { version, node, arch }) {
  if (arch !== process.arch) throw new Error('Run the verifier using the bundled node.exe');
  const runtime = join(root, 'bin/node.exe');
  const editor = join(root, 'bin/code-gpui.exe');
  const env = { ...process.env, PATH: '', NODE_OPTIONS: '', NODE_PATH: '' };
  if (run(runtime, ['--version'], { env }).trim() !== node ||
      run(editor, ['--version'], { env }).trim() !== 'Code GPUI ' + version) {
    throw new Error('Staged binaries and package versions differ. Rebuild with cargo build --locked.');
  }
  for (const asset of hostFiles.filter(file => /\.[cm]js$/.test(file))) {
    run(runtime, ['--check', join(root, 'Resources/host', asset)], { env });
  }
  run(runtime, [join(repo, 'scripts/smoke-package.mjs'), '--windows-bundle', root],
    { env, stdio: ['ignore', 'inherit', 'inherit'] });
}

function build(profile) {
  const runtime = realpathSync(process.execPath);
  const nodeDir = dirname(runtime);
  const npm = join(nodeDir, 'node_modules/npm/bin/npm-cli.js');
  const { arch } = process;
  const target = targets[arch];
  const selected = process.env.CARGO_BUILD_TARGET;
  const native = run('rustc.exe', ['-vV']).match(/^host: (\S+)/m)?.[1];
  if (!target || (selected || native) !== target) {
    throw new Error('Use matching x64 or ARM64 Node.js and MSVC Rust toolchains.');
  }
  const built = resolve(repo, process.env.CARGO_TARGET_DIR || 'target', selected || '', profile);
  checkPE(runtime, arch);
  for (const name of [...programs, search]) checkPE(join(built, name), arch);
  const metadata = run('cargo.exe', ['metadata', '--locked', '--format-version', '1',
    '--filter-platform', target]);
  return publish(dist, root => {
    for (const name of programs) copyAsset(join(built, name), join(root, 'bin', name));
    copyAsset(runtime, join(root, 'bin/node.exe'));
    const resources = join(root, 'Resources');
    const pkg = stageResources(repo, resources, join(nodeDir, 'LICENSE'), join(built, search));
    const version = run(runtime, [join(repo, 'scripts/notices.mjs'), join(resources, 'Notices')],
      { input: metadata }).trim();
    if (version !== pkg.version) throw new Error('Cargo and host package versions differ.');
    // Invoke the official distribution's npm directly, without cmd.exe,
    // install scripts, bin shims or development dependencies.
    run(runtime, [npm, 'ci', '--prefer-offline', '--omit=dev', '--ignore-scripts', '--no-bin-links',
      '--no-audit', '--no-fund', '--no-update-notifier'], { cwd: join(resources, 'host') });
    const expected = { version, arch, node: process.version };
    seal(root, expected);
    checkRuntime(root, expected);
  });
}

function main(args) {
  if (args.length > 1 || ![undefined, '--debug', '--verify', '--help', '-h'].includes(args[0])) {
    throw new Error(usage);
  }
  if (['--help', '-h'].includes(args[0])) return console.log(usage);
  if (process.platform !== 'win32' || !process.version.startsWith('v24.')) {
    throw new Error('Use the official standalone Node.js 24 Windows distribution with npm and LICENSE.');
  }
  if (args[0] === '--verify') {
    const root = join(dist, 'Code GPUI');
    checkRuntime(root, verify(root));
    console.log('Verified ' + root);
  } else {
    const output = build(args[0] === '--debug' ? 'debug' : 'release');
    console.log('Built ' + join(output, 'bin/code-gpui.exe'));
  }
}

main(process.argv.slice(2));

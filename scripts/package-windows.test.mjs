import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import test from 'node:test';
import { searchPrograms } from '../host/build-search.mjs';
import { version as codeOSS } from '../host/code-oss.mjs';
import { hostFiles, hostFolders, iconFiles, licenses, stageResources } from './package-resources.mjs';
import { checkPE, move, programs, publish, seal, verify } from './windows-bundle.mjs';

const repo = resolve(import.meta.dirname, '..');
const version = '1.2.3';
const x64 = { version, arch: 'x64', node: 'v24.5.0' };
const arm64 = { ...x64, arch: 'arm64' };

// Header-only fixtures exercise cross-architecture rejection. No fixture
// executable is run, and no registry access or toolchain is needed.
function pe(arch) {
  const bytes = Buffer.alloc(128);
  bytes.write('MZ');
  bytes.writeUInt32LE(72, 60);
  bytes.write('PE', 72);
  bytes.writeUInt16LE(arch === 'arm64' ? 0xaa64 : 0x8664, 76);
  bytes.writeUInt16LE(0x20b, 96);
  return bytes;
}

function put(path, data = 'example') {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
}

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'bundle test λ '));
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 3 }));
  const source = join(dir, 'source');
  const dist = join(dir, 'dist');
  const output = join(dist, 'Code GPUI');
  for (const name of hostFiles) {
    // Check the shared allowlist against source-controlled assets.
    put(join(source, 'host', name), name.startsWith('dist/') ? 'fixture' : readFileSync(join(repo, 'host', name)));
  }
  for (const folder of hostFolders) put(join(source, 'host', folder, 'sample/files/a.json'), folder);
  for (const name of iconFiles) put(join(source, 'host', name));
  for (const file of Object.keys(licenses)) {
    put(join(source, file), file.startsWith('host/dist/') ? 'fixture' : readFileSync(join(repo, file)));
  }
  put(join(source, 'host/dist/host.mjs'), '/* Includes Code - OSS ' + codeOSS + '\n*/\n');
  put(join(source, 'host/package.json'), JSON.stringify({
    name: 'gpui-extension-host', version, dependencies: { sample: '0.1.0' },
  }));
  put(join(source, 'host/package-lock.json'), JSON.stringify({ version, packages: { '': { version } } }));
  put(join(source, 'host/test/not-shipped.js'));
  put(join(source, 'node/LICENSE'), 'Node license');
  for (const arch of ['x64', 'arm64']) put(join(source, arch, 'rg.exe'), pe(arch));
  function assemble(root, settings = x64) {
    const resources = join(root, 'Resources');
    stageResources(source, resources, join(source, 'node/LICENSE'), join(source, settings.arch, 'rg.exe'), settings.arch, 'win32');
    put(join(resources, 'Notices/THIRD-PARTY-NOTICES.txt'));
    put(join(resources, 'host/node_modules/sample/package.json'), JSON.stringify({ name: 'sample', version: '0.1.0' }));
    for (const name of [...programs, 'node.exe']) put(join(root, 'bin', name), pe(settings.arch));
    seal(root, settings);
  }
  return { dir, source, dist, output, assemble };
}

test('the native relative layout includes the pinned host, built-ins, dependencies and notices', t => {
  const { output, dist, assemble } = fixture(t);
  assert.equal(publish(dist, assemble), output);
  assert.equal(verify(output).arch, 'x64');
  const host = join(output, 'bin', '../Resources/host');
  assert.deepEqual(readdirSync(host).sort(), ['builtin', 'dist', 'node_modules', 'package-lock.json', 'package.json', 'src']);
  const builtins = readdirSync(join(repo, 'host/builtin'), { recursive: true, withFileTypes: true });
  for (const file of builtins.filter(entry => entry.isFile())) {
    const subpath = join(file.parentPath, file.name).slice(join(repo, 'host').length);
    assert.ok(readFileSync(join(host, subpath)).length);
  }
  for (const folder of hostFolders) assert.equal(readFileSync(join(host, folder, 'sample/files/a.json'), 'utf8'), folder);
  assert.equal(readFileSync(join(output, 'Resources/Notices/Node-LICENSE.txt'), 'utf8'), 'Node license');
  for (const file of searchPrograms('win32', 'x64')) checkPE(join(host, file), 'x64');
  publish(dist, root => assemble(root, arm64));
  assert.equal(verify(output).arch, 'arm64');
  assert.deepEqual(readdirSync(dist), ['Code GPUI']);
});

test('stale bundles, missing licenses and wrong CPU types fail before publication', t => {
  const { source, dist, output, assemble } = fixture(t);
  publish(dist, assemble);
  const exe = join(output, 'bin/code-gpui.exe');
  assert.throws(() => checkPE(exe, 'arm64'), /arm64 executable/);
  assert.throws(() => checkPE(join(source, 'node/LICENSE'), 'x64'), /x64 executable/);
  assert.throws(() => publish(dist, root => assemble(root, { ...x64, version: '0.0.1' })), /versions differ/);
  put(join(source, 'x64/rg.exe'), pe('arm64'));
  assert.throws(() => publish(dist, assemble), /x64 executable at .*rg\.exe/);
  put(join(source, 'x64/rg.exe'), pe('x64'));
  put(join(source, 'host/dist/host.mjs'), '/* Includes Code - OSS 0.0.0\n*/');
  assert.throws(() => publish(dist, assemble), /pinned Code/);
  rmSync(join(source, 'node/LICENSE'));
  assert.throws(() => publish(dist, assemble), /ENOENT/);
  assert.equal(verify(output).arch, 'x64');
  assert.deepEqual(readdirSync(dist), ['Code GPUI']);
});

test('a failed smoke or late write preserves the installed bundle and added files', t => {
  const { output, dist, assemble } = fixture(t);
  publish(dist, assemble);
  assert.throws(() => publish(dist, root => {
    assemble(root, arm64);
    throw new Error('failed smoke');
  }), /failed smoke/);
  assert.equal(verify(output).arch, 'x64');
  const local = join(output, 'work.txt');
  assert.throws(() => publish(dist, root => {
    assemble(root);
    put(local, 'keep');
  }), /modified/);
  assert.throws(() => publish(dist, assemble), /modified/);
  assert.equal(readFileSync(local, 'utf8'), 'keep');
  assert.deepEqual(readdirSync(dist), ['Code GPUI']);
});

// A program that has a file of a folder open for a while. It returns once the
// file is open.
function hold(dir, file, time) {
  const sign = join(dir, 'open');
  rmSync(sign, { force: true });
  const code = 'const fs = require("node:fs"); const [file, sign, time] = process.argv.slice(1);' +
    'fs.openSync(file); fs.writeFileSync(sign, ""); setTimeout(() => {}, +time);';
  const child = spawn(process.execPath, ['-e', code, file, sign, time], { stdio: 'ignore', windowsHide: true });
  const wait = new Int32Array(new SharedArrayBuffer(4));
  for (let i = 0; i < 1000 && !existsSync(sign); i++) Atomics.wait(wait, 0, 0, 10);
  assert.ok(existsSync(sign));
  return child;
}

test('a file that another program still reads delays the bundle', { skip: process.platform !== 'win32' }, t => {
  const { dir, output, dist, assemble } = fixture(t);
  const busy = root => {
    assemble(root);
    hold(dir, join(root, 'bin/node.exe'), 1500);
  };
  publish(dist, busy);
  assert.equal(verify(output).arch, 'x64');
  // The same for the one before it.
  hold(dir, join(output, 'bin/node.exe'), 1500);
  publish(dist, root => assemble(root, arm64));
  assert.equal(verify(output).arch, 'arm64');
  assert.deepEqual(readdirSync(dist), ['Code GPUI']);
});

test('waiting for another program ends', { skip: process.platform !== 'win32' }, async t => {
  const { dir } = fixture(t);
  const from = join(dir, 'from');
  put(join(from, 'file'));
  const child = hold(dir, join(from, 'file'), 60000);
  const ended = new Promise(done => child.once('close', done));
  assert.throws(() => move(from, join(dir, 'to'), 600), /EPERM|EACCES|EBUSY/);
  child.kill();
  await ended;
  move(from, join(dir, 'to'));
  assert.deepEqual(readdirSync(join(dir, 'to')), ['file']);
  // A folder that is there is no reason to wait.
  put(join(from, 'other'));
  const start = Date.now();
  assert.throws(() => move(from, join(dir, 'to')));
  assert.ok(Date.now() - start < 5000);
});

test('unrelated directories, changed scripts and redirected outputs are refused', t => {
  const { dir, output, dist, assemble } = fixture(t);
  put(join(output, 'keep'));
  assert.throws(() => publish(dist, assemble), /generated/);
  assert.equal(readFileSync(join(output, 'keep'), 'utf8'), 'example');
  const other = join(dir, 'build');
  const built = publish(other, assemble);
  put(join(built, 'Resources/host/dist/git/extension.cjs'), 'changed');
  assert.throws(() => verify(built), /modified/);
  const alias = join(dir, 'redirected');
  symlinkSync(other, alias, process.platform === 'win32' ? 'junction' : 'dir');
  assert.throws(() => publish(alias, assemble), /real dist/);
  symlinkSync(other, join(built, 'link'), process.platform === 'win32' ? 'junction' : 'dir');
  assert.throws(() => verify(built), /link/);
});

test('the packaging CLI does not try to build on non-Windows hosts', { skip: process.platform === 'win32' }, () => {
  assert.throws(() => execFileSync(process.execPath, [join(repo, 'scripts/package-windows.mjs')],
    { stdio: 'pipe' }), /Node.js 24 Windows distribution/);
});

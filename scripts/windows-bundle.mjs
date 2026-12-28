// The native host resolves node.exe beside the editor and ../Resources/host
// relative to the editor directory. The generated inventory guards upgrades
// against overwriting unrelated or locally edited files. It is not a signature.
import { createHash } from 'node:crypto';
import {
  closeSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync,
  readdirSync, renameSync, rmSync, writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { searchPrograms } from '../host/build-search.mjs';
import { version as codeOSS } from '../host/code-oss.mjs';
import { checkHost, hostFiles, iconFiles, licenses } from './package-resources.mjs';

const marker = 'code-gpui-bundle.json';
// The editor, and what starts it without a console window.
export const programs = ['code-gpui.exe', 'code-gpui-window.exe'];
// What extensions search with. It is not on the path.
export const search = 'rg.exe';
const product = 'local.code-gpui.editor/windows/1';
const machines = new Map([['x64', 0x8664], ['arm64', 0xaa64]]);
const info = path => lstatSync(path, { throwIfNoEntry: false });
const pause = time => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, time);
const taken = ['EACCES', 'EBUSY', 'EPERM'];
// How long another program can keep a new bundle where it is.
const patience = 2 * 60 * 1000;

export function checkPE(path, arch) {
  const fd = openSync(path, 'r');
  try {
    const header = Buffer.alloc(64);
    const valid = readSync(fd, header, 0, 64, 0) === 64 && header.toString('latin1', 0, 2) === 'MZ';
    const offset = header.readUInt32LE(60);
    if (!valid || offset < 64 || readSync(fd, header, 0, 26, offset) !== 26 ||
        header.readUInt32LE(0) !== 0x4550 || header.readUInt16LE(4) !== machines.get(arch) ||
        header.readUInt16LE(24) !== 0x20b) {
      throw new Error('Expected a Windows ' + arch + ' executable at ' + path);
    }
  } finally {
    closeSync(fd);
  }
}

function inventory(root) {
  const files = [];
  const buffer = Buffer.allocUnsafe(256 * 1024);
  function visit(folder) {
    for (const name of readdirSync(join(root, folder)).sort()) {
      const relative = folder ? folder + '/' + name : name;
      const path = join(root, relative);
      const meta = lstatSync(path);
      if (meta.isDirectory()) {
        files.push([relative, null]);
        visit(relative);
      } else if (meta.isFile() && meta.nlink === 1) {
        if (relative === marker) continue;
        const fd = openSync(path, 'r');
        const hash = createHash('sha256');
        try {
          for (let n; (n = readSync(fd, buffer)) > 0;) hash.update(buffer.subarray(0, n));
        } finally {
          closeSync(fd);
        }
        files.push([relative, hash.digest('hex')]);
      } else {
        throw new Error('Unexpected link or special file at ' + path);
      }
    }
  }
  visit('');
  return files;
}

function checkLayout(root, version, arch) {
  for (const name of [...programs, 'node.exe']) checkPE(join(root, 'bin', name), arch);
  const resources = join(root, 'Resources');
  const host = join(resources, 'host');
  for (const file of searchPrograms('win32', arch)) checkPE(join(host, file), arch);
  const required = [
    ...[...hostFiles, ...iconFiles].map(file => join(host, file)),
    ...[...Object.values(licenses), 'Node-LICENSE.txt', 'THIRD-PARTY-NOTICES.txt']
      .map(file => join(resources, 'Notices', file)),
  ];
  for (const path of required) {
    const meta = lstatSync(path);
    if (!meta.isFile() || !meta.size) throw new Error('Missing package resource at ' + path);
  }
  const pkg = checkHost(host);
  if (pkg.version !== version) throw new Error('Native and extension host versions differ.');
  for (const [name, expected] of Object.entries(pkg.dependencies)) {
    if (!/^(?:@[\w.-]+\/)?[\w.-]+$/.test(name) || name === '..') throw new Error('Invalid dependency name');
    const path = join(host, 'node_modules', name, 'package.json');
    const installed = JSON.parse(readFileSync(path, 'utf8'));
    if (installed.name !== name || installed.version !== expected) throw new Error('Unexpected dependency ' + name);
  }
}

export function seal(root, { version, arch, node }) {
  checkLayout(root, version, arch);
  const manifest = { product, version, arch, node, codeOSS, files: inventory(root) };
  writeFileSync(join(root, marker), JSON.stringify(manifest, null, 2) + '\n', { flag: 'wx' });
}

export function verify(root) {
  const path = join(root, marker);
  if (!info(root)?.isDirectory() || !info(path)?.isFile() || info(path).size > 4 * 1024 * 1024) {
    throw new Error('Expected a generated Windows bundle at ' + root);
  }
  const manifest = JSON.parse(readFileSync(path, 'utf8'));
  if (manifest.product !== product || manifest.codeOSS !== codeOSS ||
      !/^v24\.\d+\.\d+$/.test(manifest.node) || !isDeepStrictEqual(manifest.files, inventory(root))) {
    throw new Error('Unrecognized or modified bundle. Move it aside before packaging again. ' + root);
  }
  checkLayout(root, manifest.version, manifest.arch);
  return manifest;
}

// Windows does not move a folder while a file in it is open. A virus scanner can
// read new files for a while, and so can a checked program that is just ending.
export function move(from, to, time = patience) {
  const end = Date.now() + time;
  for (;;) {
    try {
      return renameSync(from, to);
    } catch (error) {
      const waits = process.platform === 'win32' && taken.includes(error.code) && !info(to);
      if (!waits || Date.now() >= end) throw error;
      pause(250);
    }
  }
}

// All potentially failing assembly and smoke checks precede publication.
// Never remove a displaced bundle if a racing writer prevents rollback.
export function publish(dist, prepare) {
  if (!info(dist)) mkdirSync(dist);
  if (!lstatSync(dist).isDirectory()) throw new Error('Expected a real dist directory');
  const output = join(dist, 'Code GPUI');
  const previous = info(output) && verify(output);
  const stage = mkdtempSync(join(dist, '.code-gpui-'));
  const root = join(stage, 'Code GPUI');
  const backup = join(stage, 'previous');
  let keepBackup = false;
  try {
    mkdirSync(root);
    prepare(root);
    verify(root);
    if (previous) {
      move(output, backup);
      keepBackup = true;
      if (!isDeepStrictEqual(verify(backup), previous)) throw new Error('Previous bundle changed during packaging');
    }
    if (info(output)) throw new Error('Another bundle appeared during packaging');
    move(root, output);
    keepBackup = false;
    return output;
  } catch (error) {
    if (keepBackup) {
      try {
        if (info(output)) throw new Error('Destination occupied');
        move(backup, output);
        keepBackup = false;
      } catch (rollback) {
        throw new Error('Previous bundle retained at ' + backup + '. ' + rollback.message, { cause: error });
      }
    }
    throw error;
  } finally {
    if (!keepBackup) rmSync(stage, { recursive: true, force: true, maxRetries: 10 });
  }
}

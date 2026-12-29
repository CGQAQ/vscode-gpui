import { randomUUID } from 'node:crypto';
import fs from 'node:fs';
import { replaceFileSync } from './replace-file.mjs';

export const profileLimit = 2 * 1024 * 1024;
export class IncompleteRollback extends Error {}

// Never follow a selected symlink, read a device, or silently repair bad UTF-8
// while merging a profile. Keep missing files distinct from empty ones.
export function profileFile(path) {
  const stat = fs.lstatSync(path, { throwIfNoEntry: false });
  if (!stat) return { path, text: undefined };
  if (!stat.isFile() || stat.size > profileLimit) throw new Error('Unsupported profile file');
  const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(fs.readFileSync(path));
  return { path, text };
}

export function checkFiles(files) {
  for (const { path, text } of files) {
    if (profileFile(path).text !== text) throw new Error('Profile data changed during review');
  }
}

function stage(path, text) {
  const temp = path + '.' + randomUUID();
  try {
    fs.writeFileSync(temp, text, { flag: 'wx', flush: true, mode: 0o600 });
    return temp;
  } catch (error) {
    if (error.code !== 'EEXIST') fs.rmSync(temp, { force: true });
    throw error;
  }
}

// Memento updates and sync-key replacements each publish one private file.
export function replaceState(path, value) {
  const temp = stage(path, JSON.stringify(value));
  try { replaceFileSync(temp, path); }
  finally { fs.rmSync(temp, { force: true }); }
}

// Stage the complete batch first. Each replacement is a single rename. On
// failure restore only our own writes, never a concurrent window's newer edit.
export function commitProfileFiles(changes, checks = []) {
  const pending = [];
  const applied = [];
  try {
    for (const { file, text } of changes) {
      if (Buffer.byteLength(text) > profileLimit) throw new Error('Profile file too large');
      const item = { file, text, temp: stage(file.path, text) };
      pending.push(item);
      if (pending.length < changes.length && file.text !== undefined) item.backup = stage(file.path, file.text);
    }
    checkFiles(checks);
    for (const item of pending) {
      checkFiles([item.file]);
      replaceFileSync(item.temp, item.file.path);
      applied.push(item);
    }
  } catch (error) {
    let rollbackFailed = false;
    for (const item of applied.reverse()) {
      const { file, text, backup } = item;
      try {
        checkFiles([{ path: file.path, text }]);
        if (backup) replaceFileSync(backup, file.path);
        else fs.unlinkSync(file.path);
      } catch {
        // Leave the private copy next to the affected file for recovery.
        item.backup = undefined;
        rollbackFailed = true;
      }
    }
    if (rollbackFailed) throw new IncompleteRollback();
    throw error;
  } finally {
    for (const { temp, backup } of pending) {
      fs.rmSync(temp, { force: true });
      if (backup) fs.rmSync(backup, { force: true });
    }
  }
}

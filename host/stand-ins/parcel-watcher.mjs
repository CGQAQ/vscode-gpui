// Tells about changes in a folder, like the package "@parcel/watcher".
import { watch } from 'node:fs';
import { lstat } from 'node:fs/promises';
import { isAbsolute, join, relative, resolve, sep } from 'node:path';
import picomatch from 'picomatch';

// The package collects changes for this long, too.
const DELAY = 50;

function ignored(dir, rules = []) {
  const patterns = rules.filter(rule => picomatch.scan(rule).isGlob).map(rule => picomatch(rule, { dot: true }));
  const paths = rules.filter(rule => !picomatch.scan(rule).isGlob).map(rule => resolve(dir, rule));
  return path => paths.some(from => path === from || path.startsWith(from + sep)) ||
    patterns.some(matches => matches(relative(dir, path).replaceAll('\\', '/')) || matches(path.replaceAll('\\', '/')));
}

const there = path => lstat(path).catch(() => undefined);

async function subscribe(dir, listener, { ignore } = {}) {
  if (!isAbsolute(dir) || !(await lstat(dir)).isDirectory()) throw new Error('Not a folder: ' + dir);
  const skip = ignored(dir, ignore), changed = new Map();
  let timer, ended = false;
  async function tell() {
    timer = undefined;
    const paths = [...changed];
    changed.clear();
    const events = [];
    for (const [path, moved] of paths) {
      const info = await there(path);
      // Windows also names the folder of a file that changed.
      if (!info) events.push({ type: 'delete', path });
      else if (moved || !info.isDirectory()) events.push({ type: moved ? 'create' : 'update', path });
    }
    if (events.length && !ended) listener(null, events);
  }
  const watcher = watch(dir, { recursive: true }, (kind, name) => {
    const path = name ? join(dir, name) : dir;
    if (skip(path)) return;
    changed.set(path, changed.get(path) || kind === 'rename');
    timer ??= setTimeout(tell, DELAY);
  });
  watcher.on('error', async error => {
    if (ended) return;
    if (await there(dir)) listener(error, []);
    else listener(null, [{ type: 'delete', path: dir }]);
  });
  return { async unsubscribe() { ended = true; clearTimeout(timer); watcher.close(); } };
}

async function writeSnapshot() { throw new Error('Watching by polling needs the real package'); }

export default { subscribe, writeSnapshot, getEventsSince: writeSnapshot };

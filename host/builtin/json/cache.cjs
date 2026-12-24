// Schemas from the web that servers gave a mark, so that they only send
// them again after a change.
const { createHash } = require('node:crypto');
const { mkdir, readFile, readdir, rm, writeFile } = require('node:fs/promises');
const { join } = require('node:path');

const key = 'json-schema-cache';

module.exports = function createCache({ globalStorageUri, globalState }) {
  const folder = join(globalStorageUri.fsPath, key);
  const fits = item => typeof item?.etag === 'string' && /^[0-9a-f]{64}\.schema\.json$/.test(item.fileName) &&
    typeof item.updateTime === 'number';
  let entries = Object.fromEntries(Object.entries(globalState.get(key, {})).filter(([, item]) => fits(item)));
  const save = () => Promise.resolve(globalState.update(key, entries)).catch(() => {});

  return {
    etag: url => entries[url]?.etag,
    /** Whether the server was asked in the last hours. */
    recent: (url, hours) => Date.now() - (entries[url]?.updateTime ?? 0) < hours * 60 * 60 * 1000,
    async read(url, confirmed) {
      const entry = entries[url];
      if (!entry) return;
      try {
        const text = await readFile(join(folder, entry.fileName), 'utf8');
        if (confirmed) {
          entry.updateTime = Date.now();
          await save();
        }
        return text;
      } catch {
        delete entries[url];
        await save();
      }
    },
    async store(url, etag, text) {
      const fileName = createHash('sha256').update(url).digest('hex') + '.schema.json';
      try {
        await mkdir(folder, { recursive: true });
        await writeFile(join(folder, fileName), text);
        entries[url] = { etag, fileName, updateTime: Date.now() };
      } catch { delete entries[url]; }
      await save();
    },
    async clear() {
      const names = await readdir(folder).catch(() => []);
      await Promise.all(names.filter(name => name.endsWith('.schema.json')).map(name => rm(join(folder, name), { force: true }).catch(() => {})));
      entries = {};
      await save();
    },
  };
};

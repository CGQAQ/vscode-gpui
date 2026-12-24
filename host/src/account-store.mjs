import { profileFile, replaceState } from './profile-files.mjs';

const keyOf = (provider, account) => JSON.stringify([provider, account]);
const lower = id => String(id).toLowerCase();
const table = value => value && typeof value === 'object' && !Array.isArray(value) ? value : {};
const rows = value => Array.isArray(value) ? value.filter(row => typeof row?.id === 'string') : [];

// Which extensions may use an account, when they did, and which account each
// one prefers. Names only, never a token. Every window reads the same file, so
// each change starts from what is there now.
export function createAccountStore(shared, own) {
  function read(path) {
    try {
      const { text } = profileFile(path);
      return text === undefined ? {} : table(JSON.parse(text));
    } catch { return {}; }
  }
  function change(path, section, key, value) {
    const state = read(path);
    const entries = state[section] = { ...table(state[section]) };
    if (value === undefined || Array.isArray(value) && !value.length) delete entries[key];
    else entries[key] = value;
    replaceState(path, state);
  }
  const listed = (section, provider, account) => rows(table(read(shared)[section])[keyOf(provider, account)]);

  const store = {
    allowed: (provider, account) => listed('allowed', provider, account),
    // Undefined if nobody has decided yet.
    isAllowed(provider, account, extension) {
      return store.allowed(provider, account).find(row => row.id === lower(extension))?.allowed;
    },
    allow(provider, account, extensions) {
      const list = store.allowed(provider, account);
      for (const { id, name, allowed } of extensions) {
        const row = list.find(row => row.id === lower(id));
        if (row) Object.assign(row, { name, allowed });
        else list.push({ id: lower(id), name, allowed });
      }
      change(shared, 'allowed', keyOf(provider, account), list);
    },
    usages: (provider, account) => listed('usages', provider, account),
    use(provider, account, { id, name, scopes }) {
      const all = store.usages(provider, account), old = all.find(row => row.id === lower(id));
      // Some extensions ask again and again.
      if (old && Date.now() - old.lastUsed < 60_000 && String(old.scopes) === String(scopes)) return;
      const list = all.filter(row => row !== old);
      list.push({ id: lower(id), name, scopes: [...scopes], lastUsed: Date.now() });
      change(shared, 'usages', keyOf(provider, account), list);
    },
    forget(provider, account) {
      for (const section of ['allowed', 'usages']) change(shared, section, keyOf(provider, account));
    },
    // The choice for this workspace, or else the latest one of any window.
    preference(provider, extension) {
      for (const path of [own, shared]) {
        const label = table(table(read(path).preferred)[lower(extension)])[provider];
        if (typeof label === 'string') return label;
      }
    },
    prefer(provider, extension, label) {
      for (const path of [own, shared]) {
        const choices = { ...table(table(read(path).preferred)[lower(extension)]) };
        if (label === undefined) delete choices[provider];
        else choices[provider] = label;
        change(path, 'preferred', lower(extension), Object.keys(choices).length ? choices : undefined);
      }
    },
    // The extensions that prefer an account of any provider.
    choosers: () => new Set([own, shared].flatMap(path => Object.keys(table(read(path).preferred)))),
  };
  return store;
}

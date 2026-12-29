import { fromNow } from 'vs/base/common/date.js';
import { say } from './words.mjs';

const preferences = { tooltip: say('Manage account preferences for this extension'), icon: 'settings-gear' };
const details = { tooltip: say('View extension details'), icon: 'info' };

// The lists behind the Accounts menu and its commands.
export function createAccountCommands({ store, providers, accountsOf, createSession, prefer, signOut, choose, inform, notify, names, openExtension }) {
  const nameOf = id => names.get(id);

  async function everyone() {
    const rows = [];
    for (const { id, label: description } of providers.values()) {
      for (const { label } of await accountsOf(id).catch(() => [])) {
        rows.push({ label, description, target: { providerId: id, accountLabel: label } });
      }
    }
    return rows;
  }

  async function manageAccounts() {
    const placeholder = say('Select an account to manage');
    const items = await everyone();
    if (!items.length) return void await choose({ placeholder, items: [{ label: say('There are no active accounts.') }] });
    const target = (await choose({ placeholder, items, matchOnDescription: true }))?.chosen?.[0]?.target;
    if (!target) return;
    const answer = await choose({
      title: say`Manage '${target.accountLabel}'`, placeholder: say('Select an action'), back: true,
      items: [{ label: say('Manage Trusted Extensions'), run: trustedExtensions }, { label: say('Sign Out'), run: signOut }],
    });
    if (answer?.back) return manageAccounts();
    return answer?.chosen?.[0]?.run(target);
  }

  async function trustedExtensions(target) {
    target ??= (await choose({
      placeholder: say('Pick an account to manage trusted extensions for'), matchOnDescription: true, items: await everyone(),
    }))?.chosen?.[0]?.target;
    if (!target) return;
    const { providerId, accountLabel } = target;
    const used = new Map(store.usages(providerId, accountLabel).map(row => [row.id, row.lastUsed]));
    const items = store.allowed(providerId, accountLabel).filter(({ id }) => names.has(id))
      .sort((a, b) => (used.get(b.id) ?? 0) - (used.get(a.id) ?? 0))
      .map(({ id, allowed }) => ({
        id, label: nameOf(id), picked: allowed !== false, buttons: [details, preferences],
        description: used.has(id) ? say`Last used this account ${fromNow(used.get(id), true)}` : say('Has not used this account'),
      }));
    if (!items.length) return inform(say('This account has not been used by any extensions.'));
    const answer = await choose({
      title: say('Manage Trusted Extensions'), placeholder: say('Choose which extensions can access this account'), items, many: true,
    });
    if (answer?.button === details) return openExtension(answer.item.id);
    if (answer?.button === preferences) return extensionPreferences(answer.item.id, providerId);
    if (!answer) return;
    store.allow(providerId, accountLabel, items.map(item =>
      ({ id: item.id, name: item.label, allowed: answer.chosen.includes(item) })));
  }

  async function chooseExtension() {
    const chosen = store.choosers();
    const items = [...names].filter(([id]) => chosen.has(id)).map(([id, label]) => ({ id, label }))
      .sort((a, b) => a.label.localeCompare(b.label));
    if (!items.length) return void inform('No extension uses an account yet.');
    return (await choose({
      title: say('Manage Extension Account Preferences'), items,
      placeholder: say('Select an extension to manage account preferences for'),
    }))?.chosen?.[0]?.id;
  }

  async function chooseProvider(extension) {
    const items = [];
    for (const { id, label } of providers.values()) {
      const accounts = await accountsOf(id).catch(() => []);
      if (accounts.some(account => store.isAllowed(id, account.label, extension))) items.push({ id, label });
    }
    if (!items.length) return void inform(say('This extension has not used any accounts yet.'));
    if (items.length === 1) return items[0].id;
    return (await choose({
      title: say('Manage Extension Account Preferences'), items,
      placeholder: say('Select an authentication provider to manage account preferences for'),
    }))?.chosen?.[0]?.id;
  }

  async function extensionPreferences(extension, providerId) {
    extension = (typeof extension === 'string' ? extension : await chooseExtension())?.toLowerCase();
    if (!extension) return;
    if (!names.has(extension)) throw new Error('No extension with id ' + extension);
    providerId ??= await chooseProvider(extension);
    const provider = providers.get(providerId);
    if (!provider) return;
    const accounts = await accountsOf(providerId);
    const current = store.preference(providerId, extension);
    const items = accounts.map(({ label }) => ({ label, account: label,
      description: label === current ? say('Current account') : undefined }));
    // A new account starts with what the extension asked for the last time.
    const last = accounts.flatMap(({ label }) => store.usages(providerId, label))
      .filter(row => row.id === extension).sort((a, b) => b.lastUsed - a.lastUsed)[0];
    if (provider.multiple && last) items.push({ separator: true }, { label: say('Use a new account...'), scopes: last.scopes });
    if (!items.length) return inform(say('No accounts are currently used by this extension.'));
    const item = (await choose({
      title: say`'${nameOf(extension)}' Account Preferences For This Workspace`, items,
      placeholder: say`Manage '${nameOf(extension)}' account preferences for ${provider.label}...`,
    }))?.chosen?.[0];
    if (!item) return;
    let label = item.account;
    if (!label) {
      try { label = (await createSession(provider, item.scopes, {})).account.label; }
      catch { return notify('Could not sign in with ' + provider.label + '.', 'warn'); }
    }
    if (label !== current) prefer(provider, extension, label);
  }

  return { manageAccounts, trustedExtensions, extensionPreferences };
}

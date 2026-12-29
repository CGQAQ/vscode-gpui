import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { CancellationError } from 'vs/base/common/errors.js';
import { findSessions, isChallenge, newSession, scopesOf } from './account-challenges.mjs';
import { createAccountCommands } from './account-commands.mjs';
import { createAccountRequests } from './account-requests.mjs';
import { say } from './words.mjs';

const signOutCommand = 'codeGPUI.accounts.signOut';
const manageCommand = 'workbench.action.manageAccounts';
const trustCommand = '_manageTrustedExtensionsForAccount';
const preferCommand = '_manageAccountPreferencesForExtension';
const dynamicCommand = 'workbench.action.removeDynamicAuthenticationProviders';
const sessionKey = session => JSON.stringify([
  session.id, session.account.id, session.account.label, [...session.scopes].sort(), session.authorizationServer,
]);
const unique = sessions => [...new Map(sessions.map(({ account }) => [account.label, account])).values()];

// Tokens belong to the extension's provider and never enter a dialog, a menu
// or a file of the workbench. The store keeps who may use which account.
export function createAccounts({ ext, activate, request, ui, send, extensions, store, execute }) {
  const auth = ext.ExtHostAuthentication;
  const providers = new Map();
  const declared = new Map();
  const names = new Map();
  function add(list) {
    for (const extension of list) {
      names.set(extension.identifier.value.toLowerCase(), extension.displayName || extension.name);
      const declarations = extension.contributes?.authentication;
      if (!Array.isArray(declarations)) continue;
      for (const item of declarations) {
        if (typeof item?.id === 'string' && typeof item.label === 'string') declared.set(item.id, item.label);
      }
    }
  }
  add(extensions);
  let pending = Promise.resolve();

  function secret(extension, operation) {
    const run = pending.then(async () => {
      const { ok, value } = await request({ type: 'secret', extension, operation });
      if (!ok) throw new Error('Secret storage operation failed or was cancelled');
      if (operation.action === 'store' || operation.action === 'delete') {
        await ext.ExtHostSecretState.$onDidChangePassword({ extensionId: extension, key: operation.key });
      } else return value ?? undefined;
    });
    pending = run.catch(() => {});
    return run;
  }
  function provider(id) {
    const entry = providers.get(id);
    if (!entry) throw new Error('No authentication provider registered for ' + id);
    return entry;
  }
  async function ensureProvider(id) {
    if (!providers.has(id)) await activate('onAuthenticationRequest:' + id);
    provider(id);
  }
  function check(entry, token) {
    if (entry !== providers.get(entry.id) || token?.isCancellationRequested) throw new Error('Sign-in cancelled');
  }
  function invalidate(entry) {
    entry.source.dispose(true);
    entry.source = new CancellationTokenSource();
  }
  async function sessionsFor(entry, scopes, options = {}) {
    const token = entry.source.token;
    const sessions = await findSessions(auth, entry, scopes, options);
    check(entry, token);
    return sessions.filter(session => !options.account || options.account.id === session.account.id);
  }
  const accountsOf = async id => unique(await sessionsFor(provider(id)));
  // Code OSS's SignOutOfAccountAction and MainThreadAuthentication both
  // delegate to the service. Only the reverse call enters the provider.
  async function removeSession(id, sessionId) {
    const entry = provider(id);
    const token = entry.source.token;
    await auth.$removeSession(id, sessionId);
    check(entry);
    if (!token.isCancellationRequested) {
      invalidate(entry);
      void refresh(entry);
      await auth.$onDidChangeAuthenticationSessions(id, entry.label);
    }
  }

  // What the Accounts button shows.
  let scheduled, shown = '';
  function publish() {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      const list = [...providers.values()].filter(entry => !entry.id.startsWith('__'));
      const snapshot = {
        type: 'accounts', requests: requests.list(),
        providers: list.map(({ id, label, accounts, failed }) =>
          ({ id, label, accounts: accounts.map(account => account.label), failed })),
        clients: [...new Set(list.flatMap(({ id, accounts }) =>
          accounts.flatMap(({ label }) => store.usages(id, label).map(row => row.id))))],
      };
      const text = JSON.stringify(snapshot);
      if (text !== shown) send(snapshot);
      shown = text;
    });
  }
  async function refresh(entry) {
    try {
      const accounts = unique(await auth.$getSessions(entry.id, undefined, {}));
      if (entry !== providers.get(entry.id)) return;
      Object.assign(entry, { accounts, failed: undefined });
    } catch { entry.failed = true; }
    publish();
  }

  function prefer(entry, extension, label) {
    store.prefer(entry.id, extension, label);
    requests.settled(entry, extension, label);
    void auth.$onDidChangeAuthenticationSessions(entry.id, entry.label, [extension]);
  }
  function use(entry, client, session) {
    store.use(entry.id, session.account.label, { ...client, scopes: session.scopes });
    publish();
    return session;
  }
  const createSession = (entry, scopes, options) => newSession(auth, entry, scopes, options).then(session => {
    check(entry);
    return session;
  });

  // Choose among accounts that have a session and those without one.
  async function select(entry, client, scopes, sessions, options = {}) {
    const accounts = await accountsOf(entry.id);
    const items = sessions.filter((s, at) => sessions.findIndex(o => o.account.label === s.account.label) === at)
      .map(session => ({ label: session.account.label, session }));
    for (const account of accounts) {
      if (!items.some(item => item.label === account.label)) items.push({ label: account.label, account });
    }
    items.push({ label: say('Sign in to another account') });
    const token = entry.source.token;
    const picked = await request({
      type: 'pick', title: say`The extension '${client.name}' wants to access a ${entry.label} account`,
      placeholder: say`Select an account for '${client.name}' to use or Esc to cancel`,
      items: items.map(({ label }, handle) => ({ handle, label })), options: { ignoreFocusOut: true, keepOrder: true },
    }, token);
    check(entry, token);
    const item = picked.ok && Number.isInteger(picked.value) && items[picked.value];
    if (!item) return;
    let { session } = item;
    if (session) {
      // A provider can change its sessions while the list is open, also
      // without a notification.
      const chosen = sessionKey(session);
      session = (await sessionsFor(entry, scopes, { ...options, silent: true })).find(s => sessionKey(s) === chosen);
      if (!session) throw new Error('Sign-in cancelled');
    } else session = await createSession(entry, scopes, { ...options, account: item.account ?? options.account });
    store.allow(entry.id, session.account.label, [{ ...client, allowed: true }]);
    prefer(entry, client.id, session.account.label);
    return session;
  }

  // Sign in, and ask what to do if it became another account.
  async function signIn(entry, scopes, options) {
    const { account } = options;
    for (;;) {
      const session = await createSession(entry, scopes, options);
      const { label } = session.account;
      if (!account || account.label === label) return session;
      const answer = await ui.modalMessage('warn', say('Incorrect account detected'),
        say`The chosen account, ${label}, does not match the requested account, ${account.label}.`,
        [{ handle: 0, title: say`Keep ${label}` }, { handle: 1, title: say`Login with ${account.label}` }], entry.source.token);
      if (answer === undefined) throw new CancellationError();
      if (answer === 0) return session;
    }
  }

  const requests = createAccountRequests({
    store, sessionsFor, createSession, prefer, select, changed: publish,
    notify: (...args) => notify(...args),
    async confirm(entry, client, label) {
      const answer = await ui.modalMessage('info', say`The extension '${client.name}' wants to access the ${entry.label} account '${label}'.`, undefined, [{ handle: 1, title: say('Allow') }, { handle: 2, title: say('Deny') }],
        entry.source.token);
      return answer === undefined ? undefined : answer === 1;
    },
  });

  const services = {
    MainThreadSecretState: {
      $getPassword: (id, key) => secret(id, { action: 'get', key }),
      $getKeys: id => secret(id, { action: 'keys' }),
      $setPassword: (id, key, value) => secret(id, { action: 'store', key, value }),
      $deletePassword: (id, key) => secret(id, { action: 'delete', key }),
    },
    MainThreadAuthentication: {
      $registerAuthenticationProvider({ id, label, supportsMultipleAccounts, supportsChallenges }) {
        if (providers.has(id)) throw new Error('Authentication provider already registered');
        const entry = { id, label, multiple: !!supportsMultipleAccounts, challenges: !!supportsChallenges, accounts: [], source: new CancellationTokenSource() };
        providers.set(id, entry);
        // The provider waits for this answer before it can say who is signed in.
        void refresh(entry);
      },
      $ensureProvider: ensureProvider,
      $unregisterAuthenticationProvider(id) {
        const entry = providers.get(id);
        providers.delete(id);
        entry?.source.dispose(true);
        if (entry) requests.clear(entry);
        publish();
        // Don't echo unregister. Its owner is waiting on this acknowledgement.
      },
      $sendDidChangeSessions(id, event) {
        const entry = providers.get(id);
        if (!entry) return;
        const gone = event.removed ?? [], news = [...event.changed ?? [], ...event.added ?? []];
        // Another account does not end a question about one that is still there.
        if (gone.length || event.changed?.length) invalidate(entry);
        if (gone.length) {
          requests.removed(entry, gone);
          void refresh(entry);
        }
        entry.accounts = unique([...entry.accounts.map(account => ({ account })), ...news]);
        if (news.length) entry.failed = undefined;
        if (event.added?.length) void requests.added(entry, event.added);
        publish();
        return auth.$onDidChangeAuthenticationSessions(id, entry.label);
      },
      $getAccounts: accountsOf,
      $removeSession: removeSession,
      async $getSession(id, scopes, extension, name, options = {}) {
        if (!Array.isArray(scopes) && !isChallenge(scopes)) throw new Error('Expected a list of scopes');
        const entry = provider(id);
        const client = { id: extension.toLowerCase(), name };
        const { account, authorizationServer, silent, forceNewSession, createIfNone, clearSessionPreference } = options;
        if ((silent && (forceNewSession || createIfNone)) || (forceNewSession && createIfNone))
          throw new Error('Conflicting authentication session options');
        const asks = !!(createIfNone || forceNewSession);
        const opts = { account, authorizationServer };
        const token = entry.source.token;
        const sessions = await sessionsFor(entry, scopes, { ...opts, silent: !asks });
        check(entry, token);
        if (clearSessionPreference) store.prefer(id, client.id, undefined);
        const wish = store.preference(id, client.id);
        const preferred = account ? sessions[0] : sessions.find(session => session.account.label === wish);
        const allowed = session => store.isAllowed(id, session.account.label, client.id) === true;
        if (!forceNewSession && sessions.length) {
          if (preferred && allowed(preferred)) return use(entry, client, preferred);
          if (!entry.multiple && allowed(sessions[0])) return use(entry, client, sessions[0]);
        }
        if (!asks) {
          if (!preferred) {
            const usable = sessions.filter(allowed);
            if (usable.length === 1) return use(entry, client, usable[0]);
          }
          if (!silent && sessions.length) requests.access(entry, client, scopes, opts, sessions);
          else if (!silent) requests.signIn(entry, client, scopes, opts);
          return;
        }

        const known = !forceNewSession && (!entry.multiple || account) ? sessions[0] : undefined;
        const shows = [forceNewSession, createIfNone].find(value => typeof value === 'object');
        const reply = await request({
          type: 'consent', provider: entry.label, extension, name, scopes: known?.scopes ?? scopesOf(scopes),
          account: known?.account.label ?? account?.label, again: !!(forceNewSession && sessions.length),
          detail: typeof shows?.detail === 'string' ? shows.detail : undefined,
        }, token);
        if (!reply.ok) throw new Error('User did not consent to login.');
        check(entry, token);
        const now = forceNewSession ? [] : await sessionsFor(entry, scopes, { ...opts, silent: true });
        check(entry, token);
        let session;
        if (known) {
          // The answer was about this session, and the provider can have
          // changed it without a notification.
          session = now.find(s => sessionKey(s) === sessionKey(known));
          if (!session) throw new Error('Sign-in cancelled');
        } else if (now.length && entry.multiple && !account) {
          session = await select(entry, client, scopes, now, opts);
          if (!session) throw new CancellationError();
          return use(entry, client, session);
        } else session = now[0] ?? await signIn(entry, scopes, { ...opts, account: account ?? preferred?.account });
        store.allow(id, session.account.label, [{ ...client, allowed: true }]);
        void requests.added(entry, [session]);
        prefer(entry, client.id, session.account.label);
        return use(entry, client, session);
      },
    },
  };

  const notify = (text, level = 'info') => send({ type: 'message', level, text });
  async function pick(placeholder, labels, token) {
    const answer = await request({ type: 'pick', title: say('Sign Out'), placeholder,
      items: labels.map((label, handle) => ({ handle, label })) }, token);
    if (answer.ok && Number.isInteger(answer.value) && Object.hasOwn(labels, answer.value)) return answer.value;
  }

  async function signOut(target) {
    try {
      let id = target?.providerId;
      if (!target) {
        const choices = new Map(declared);
        for (const [key, entry] of providers) choices.set(key, entry.label);
        const rows = [...choices];
        if (!rows.length) return notify('No extension authentication providers are available.');
        const index = rows.length === 1 ? 0 :
          await pick('Choose an authentication provider', rows.map(([key, label]) => label + ' (' + key + ')'));
        if (index === undefined) return;
        id = rows[index][0];
      }
      await ensureProvider(id);
      const entry = provider(id);
      const token = entry.source.token;
      const sessions = await sessionsFor(entry);
      const accounts = [...new Map(sessions.map(s => [s.account.id, s.account])).values()]
        .filter(account => !target || account.label === target.accountLabel);
      if (!accounts.length) return notify('No matching account is signed in.');
      if (new Set(accounts.map(a => a.label)).size !== accounts.length) {
        return notify('Cannot distinguish accounts with the same name. Use the provider to sign out.', 'warn');
      }
      const selection = target ? 0 : await pick('Choose an account from ' + entry.label, accounts.map(a => a.label), token);
      if (selection === undefined || token.isCancellationRequested) return;
      const account = accounts[selection];
      const selected = sessions.filter(s => s.account.id === account.id);
      const clients = new Set([...store.usages(id, account.label), ...store.allowed(id, account.label).filter(row => row.allowed)]
        .map(row => names.get(row.id) ?? row.name));
      const detail = 'Provider: ' + entry.label + ' (' + id + ')\nSessions: ' + selected.length +
        '\nThis signs the account out for all extensions.' +
        (clients.size ? '\nUsed by: ' + [...clients].join(', ') : '');
      const choice = await ui.modalMessage('warn', 'Sign out of ' + account.label + '?', detail,
        [{ title: say('Sign Out'), handle: 1 }], token);
      if (choice !== 1 || token.isCancellationRequested) return;
      // An approved session may have disappeared, been replaced, or been
      // reassigned while the picker, prompt or a previous removal was open.
      for (const session of selected) {
        check(entry);
        const current = entry.source.token;
        const active = await sessionsFor(entry);
        check(entry, current);
        if (!active.some(s => sessionKey(s) === sessionKey(session))) throw new Error('Session changed');
        await removeSession(id, session.id);
      }
      if ((await sessionsFor(entry)).some(s => s.account.id === account.id)) throw new Error('Session still active');
      store.forget(id, account.label);
      notify('Signed out of ' + account.label + '.');
    } catch {
      // Never display a provider exception which might contain credentials.
      notify('Could not sign out. Check the current account in the extension.', 'warn');
    }
  }
  // A server is not an extension. Never inherit its contributor's grants.
  // Only an existing, explicitly selected third-party account is eligible.
  async function mcpSession(id, scopes, destination, token) {
    if (!declared.has(id) || token.isCancellationRequested) return;
    await ensureProvider(id);
    if (token.isCancellationRequested) return;
    const entry = provider(id);
    const generation = entry.source.token;
    const valid = () => !generation.isCancellationRequested && providers.get(id) === entry;
    const expected = JSON.stringify([...scopes].sort());
    const sessions = (await sessionsFor(entry, scopes)).filter(s =>
      Array.isArray(s.scopes) && JSON.stringify([...s.scopes].sort()) === expected &&
      typeof s.account?.label === 'string' && /^[^\p{Cc}\p{Bidi_Control}]{1,128}$/u.test(s.account.label));
    if (!sessions.length || !valid() || token.isCancellationRequested) return;
    const result = await request({ type: 'pick', title: 'MCP Account · ' + id,
      placeholder: 'Choose an account for ' + destination,
      items: sessions.map(({ account }, handle) => ({ handle, label: account.label })),
    }, token);
    const session = result.ok && Number.isSafeInteger(result.value) && sessions[result.value];
    if (!session || !valid() || token.isCancellationRequested) return;
    const approved = sessionKey(session);
    const detail = ['Provider ' + id, 'Account ' + session.account.label, 'Destination ' + destination,
      'Scopes ' + (scopes.join(', ') || '(none)'), 'This sends an access token to the server for this inspection.'].join('\n');
    const reply = await ui.modalMessage('warn', 'Share account access with this MCP server?', detail, [
      { handle: 0, title: say('Cancel'), isCloseAffordance: true }, { handle: 1, title: say('Allow Once') },
    ], token);
    if (reply !== 1 || !valid() || token.isCancellationRequested) return;
    // getSessions may have changed without an event while the dialog was open.
    // Approval covers only this session, account, authorization server and scope set.
    const matches = (await sessionsFor(entry, scopes)).filter(s =>
      Array.isArray(s.scopes) && JSON.stringify([...s.scopes].sort()) === expected && sessionKey(s) === approved);
    if (matches.length !== 1 || !valid() || token.isCancellationRequested) return;
    const { accessToken } = matches[0];
    if (typeof accessToken !== 'string' || !/^[\x21-\x7e]{1,16384}$/.test(accessToken)) return;
    return { accessToken, valid };
  }
  const { manageAccounts, trustedExtensions, extensionPreferences } = createAccountCommands({
    store, providers, accountsOf, createSession, prefer, signOut, notify, names, choose: ui.choose,
    inform: text => ui.modalMessage('info', text),
    openExtension: id => execute('extension.open', [id]),
  });
  // Commands can come from extensions, too. They only open lists.
  function target(value) {
    if (value === undefined) return;
    const { providerId, accountLabel } = value ?? {};
    if (typeof providerId !== 'string' || !providerId || typeof accountLabel !== 'string' || !accountLabel) {
      throw new Error('Expected providerId and accountLabel');
    }
    return { providerId, accountLabel };
  }
  const listed = [
    [manageCommand, 'Accounts: Manage Accounts', () => manageAccounts()],
    [trustCommand, 'Accounts: Manage Trusted Extensions For Account', value => trustedExtensions(target(value))],
    [preferCommand, 'Accounts: Manage Extension Account Preferences...', extensionPreferences],
    [dynamicCommand, 'Authentication: Remove Dynamic Authentication Providers', () => ui.modalMessage('info',
      'No dynamic authentication providers', 'Code GPUI forgets the sign-in for an MCP server after each inspection.')],
  ];
  if (declared.size) listed.push([signOutCommand, 'Accounts: Sign Out...', () => signOut()]);
  return {
    add, services, mcpSession,
    contributions: listed.map(([id, title]) => ({ id, title })),
    commands: new Map([
      ...listed.map(([id, , run]) => [id, run]),
      ['workbench.extensions.action.manageAccountPreferences', extensionPreferences],
      ['_signOutOfAccount', value => {
        if (!value) throw new Error('Expected providerId and accountLabel');
        return signOut(target(value));
      }],
    ]),
    // Only the Accounts menu itself can answer a request.
    act({ action, id, extension, provider: providerId, account }) {
      if (action === 'request') return requests.run(id);
      if (action === 'prefer') return extensionPreferences(extension);
      if (action === 'retry') return Promise.all([...providers.values()].filter(entry => entry.failed).map(refresh));
      const chosen = target({ providerId, accountLabel: account });
      return action === 'signOut' ? signOut(chosen) : trustedExtensions(chosen);
    },
  };
}

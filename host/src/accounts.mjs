import { CancellationTokenSource } from 'vs/base/common/cancellation.js';

const signOutCommand = 'codeGPUI.accounts.signOut';
const sessionKey = session => JSON.stringify([
  session.id, session.account.id, session.account.label, [...session.scopes].sort(), session.authorizationServer,
]);

// Keep authorizations in the current host only. Tokens belong to the
// extension's provider and never enter the workbench consent dialog.
export function createAccounts({ ext, activate, request, ui, send, extensions }) {
  const auth = ext.ExtHostAuthentication;
  const providers = new Map();
  const declared = new Map();
  for (const extension of extensions) {
    const declarations = extension.contributes?.authentication;
    if (!Array.isArray(declarations)) continue;
    for (const item of declarations) {
      if (typeof item?.id === 'string' && typeof item.label === 'string') declared.set(item.id, item.label);
    }
  }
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
    const sessions = await auth.$getSessions(entry.id, scopes, options);
    check(entry, token);
    return sessions.filter(session => !options.account || options.account.id === session.account.id);
  }
  // Code OSS's SignOutOfAccountAction and MainThreadAuthentication both
  // delegate to the service. Only the reverse call enters the provider.
  async function removeSession(id, sessionId) {
    const entry = provider(id);
    const token = entry.source.token;
    await auth.$removeSession(id, sessionId);
    check(entry);
    entry.grants.delete(sessionId);
    if (!token.isCancellationRequested) {
      invalidate(entry);
      await auth.$onDidChangeAuthenticationSessions(id, entry.label);
    }
  }
  const services = {
    MainThreadSecretState: {
      $getPassword: (id, key) => secret(id, { action: 'get', key }),
      $getKeys: id => secret(id, { action: 'keys' }),
      $setPassword: (id, key, value) => secret(id, { action: 'store', key, value }),
      $deletePassword: (id, key) => secret(id, { action: 'delete', key }),
    },
    MainThreadAuthentication: {
      $registerAuthenticationProvider({ id, label }) {
        if (providers.has(id)) throw new Error('Authentication provider already registered');
        providers.set(id, { id, label, grants: new Map(), source: new CancellationTokenSource() });
      },
      $ensureProvider: ensureProvider,
      $unregisterAuthenticationProvider(id) {
        const entry = providers.get(id);
        providers.delete(id);
        entry?.source.dispose(true);
        entry?.grants.clear();
        // Don't echo unregister. Its owner is waiting on this acknowledgement.
      },
      $sendDidChangeSessions(id, event) {
        const entry = providers.get(id);
        if (!entry) return;
        invalidate(entry);
        for (const session of event.removed ?? []) entry.grants.delete(session.id);
        return auth.$onDidChangeAuthenticationSessions(id, entry.label);
      },
      async $getAccounts(id) {
        const sessions = await sessionsFor(provider(id));
        return [...new Map(sessions.map(s => [s.account.id, s.account])).values()];
      },
      $removeSession: removeSession,
      async $getSession(id, scopes, extension, _name, options = {}) {
        if (!Array.isArray(scopes)) throw new Error('Authentication challenges are unsupported');
        const entry = provider(id);
        const { account, authorizationServer, silent, forceNewSession, createIfNone, clearSessionPreference } = options;
        if ((silent && (forceNewSession || createIfNone)) || (forceNewSession && createIfNone))
          throw new Error('Conflicting authentication session options');
        const opts = { account, authorizationServer };
        const grant = session => JSON.stringify([extension, sessionKey(session), [...scopes].sort(), authorizationServer]);
        const token = entry.source.token;
        const sessions = forceNewSession ? [] : await sessionsFor(entry, scopes, opts);
        check(entry, token);
        if (!clearSessionPreference) {
          const granted = sessions.find(s => entry.grants.get(s.id)?.has(grant(s)));
          if (granted) return granted;
        }
        if (silent || (!createIfNone && !forceNewSession)) return;
        let session = sessions[0];
        if (sessions.length > 1) {
          const picked = await request({ type: 'pick', title: 'Choose an account for ' + extension,
            items: sessions.map(({ account }, handle) => ({ handle, label: account.label })) }, token);
          check(entry, token);
          if (!picked.ok || !Number.isInteger(picked.value) || !sessions[picked.value]) throw new Error('Sign-in cancelled');
          session = sessions[picked.value];
        }
        const approve = async (candidate, current) => {
          const reply = await request({ type: 'consent', provider: entry.label + ' (' + id + ')',
            extension, account: candidate?.account.label ?? account?.label, scopes: candidate?.scopes ?? scopes }, current);
          if (!reply.ok) throw new Error('Sign-in cancelled');
        };
        await approve(session, token);
        check(entry, token);
        if (session) {
          // A provider can change its sessions while consent is pending,
          // including providers that don't send a change notification.
          const approved = sessionKey(session);
          session = (await sessionsFor(entry, scopes, opts)).find(s => sessionKey(s) === approved);
          check(entry, token);
          if (!session) throw new Error('Sign-in cancelled');
        } else {
          const created = await auth.$createSession(id, scopes, opts);
          check(entry);
          if (account && account.id !== created.account.id) throw new Error('Unexpected account');
          // Creation may fire an "added" event. Verify the new session still
          // exists, and never apply consent for a narrower set of scopes.
          const current = entry.source.token;
          const key = sessionKey(created);
          session = (await sessionsFor(entry, scopes, opts)).find(s => sessionKey(s) === key);
          if (!session) throw new Error('Sign-in cancelled');
          const requested = new Set(scopes);
          if (session.scopes.some(scope => !requested.has(scope)) || (account && session.account.label !== account.label)) {
            await approve(session, current);
          }
          check(entry, current);
        }
        if (!entry.grants.has(session.id)) entry.grants.set(session.id, new Map());
        entry.grants.get(session.id).set(grant(session), extension);
        return session;
      },
    },
  };

  const notify = (text, level = 'info') => send({ type: 'message', level, text });
  async function pick(placeholder, labels, token) {
    const answer = await request({ type: 'pick', title: 'Sign Out', placeholder,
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
      const clients = new Set(selected.flatMap(s => [...(entry.grants.get(s.id)?.values() ?? [])]));
      const detail = 'Provider: ' + entry.label + ' (' + id + ')\nSessions: ' + selected.length +
        '\nThis signs the account out for all extensions.' +
        (clients.size ? '\nAccess granted to: ' + [...clients].join(', ') : '');
      const choice = await ui.modalMessage('warn', 'Sign out of ' + account.label + '?', detail,
        [{ title: 'Sign Out', handle: 1 }], token);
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
      { handle: 0, title: 'Cancel', isCloseAffordance: true }, { handle: 1, title: 'Allow Once' },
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
  return {
    services, mcpSession,
    contributions: declared.size ? [{ id: signOutCommand, title: 'Accounts: Sign Out...' }] : [],
    commands: new Map([
      [signOutCommand, () => signOut()],
      ['_signOutOfAccount', target => {
        if (typeof target?.providerId !== 'string' || !target.providerId ||
            typeof target.accountLabel !== 'string' || !target.accountLabel) throw new Error('Expected providerId and accountLabel');
        return signOut(target);
      }],
    ]),
  };
}

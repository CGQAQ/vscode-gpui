// Keep authorizations in the current host only. Tokens belong to the
// extension's provider and never enter the workbench consent dialog.
export function createAccounts({ ext, activate, request }) {
  const auth = ext.ExtHostAuthentication;
  const providers = new Map();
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
  return {
    MainThreadSecretState: {
      $getPassword: (id, key) => secret(id, { action: 'get', key }),
      $getKeys: id => secret(id, { action: 'keys' }),
      $setPassword: (id, key, value) => secret(id, { action: 'store', key, value }),
      $deletePassword: (id, key) => secret(id, { action: 'delete', key }),
    },
    MainThreadAuthentication: {
      $registerAuthenticationProvider({ id, label }) {
        providers.set(id, { label, grants: new Map() });
      },
      async $ensureProvider(id) {
        if (!providers.has(id)) await activate('onAuthenticationRequest:' + id);
        provider(id);
      },
      $unregisterAuthenticationProvider(id) {
        providers.delete(id);
        // The provider's own disposal is waiting for this acknowledgement.
      },
      $sendDidChangeSessions(id, event) {
        const entry = provider(id);
        for (const session of event.removed ?? []) entry.grants.delete(session.id);
        return auth.$onDidChangeAuthenticationSessions(id, entry.label);
      },
      async $getAccounts(id) {
        const sessions = await auth.$getSessions(id, undefined, {});
        return [...new Map(sessions.map(s => [s.account.id, s.account])).values()];
      },
      async $removeSession(id, sessionId) {
        provider(id).grants.delete(sessionId);
        await auth.$removeSession(id, sessionId);
      },
      async $getSession(id, scopes, extension, _name, options = {}) {
        if (!Array.isArray(scopes)) throw new Error('Authentication challenges are unsupported');
        const entry = provider(id);
        const { account, authorizationServer, silent, forceNewSession, createIfNone, clearSessionPreference } = options;
        if ((silent && (forceNewSession || createIfNone)) || (forceNewSession && createIfNone))
          throw new Error('Conflicting authentication session options');
        const opts = { account, authorizationServer };
        const grant = session => JSON.stringify([extension, session.account.id, [...scopes].sort(),
          [...session.scopes].sort(), authorizationServer]);
        const sessions = forceNewSession ? [] : (await auth.$getSessions(id, scopes, opts))
          .filter(session => !account || account.id === session.account.id);
        if (!clearSessionPreference) {
          const granted = sessions.find(s => entry.grants.get(s.id)?.has(grant(s)));
          if (granted) return granted;
        }
        if (silent || (!createIfNone && !forceNewSession)) return;
        let session = sessions[0];
        if (sessions.length > 1) {
          const picked = await request({ type: 'pick', title: 'Choose an account for ' + extension,
            items: sessions.map(({ account }, handle) => ({ handle, label: account.label })) });
          if (!picked.ok || !sessions[picked.value]) throw new Error('Sign-in cancelled');
          session = sessions[picked.value];
        }
        const reply = await request({ type: 'consent', provider: entry.label + ' (' + id + ')',
          extension, account: session?.account.label ?? account?.label, scopes: session?.scopes ?? scopes });
        if (!reply.ok || entry !== providers.get(id)) throw new Error('Sign-in cancelled');
        session ??= await auth.$createSession(id, scopes, opts);
        if (account && account.id !== session.account.id) throw new Error('Unexpected account');
        if (!entry.grants.has(session.id)) entry.grants.set(session.id, new Set());
        entry.grants.get(session.id).add(grant(session));
        return session;
      },
    },
  };
}

import { scopesMatch } from 'vs/base/common/oauth.js';
import { isChallenge } from './account-challenges.mjs';
import { say } from './words.mjs';
import { getAuthenticationSessionRequestKey } from 'vs/workbench/services/authentication/common/authentication.js';

// An extension that asks for a session without a question waits here. The
// Accounts menu lists what it wants, and its button counts it.
export function createAccountRequests({ store, sessionsFor, createSession, prefer, select, confirm, notify, changed }) {
  let sequence = 0;
  // Extensions that need the same session share one sign-in.
  const signIns = new Map();
  const accesses = new Map();
  const keyOf = (entry, scopes, options, ...more) =>
    JSON.stringify([entry.id, getAuthenticationSessionRequestKey(scopes, options), ...more]);

  function remove(requests, key) {
    if (requests.delete(key)) changed();
  }

  async function signIn(key, job, client) {
    const { entry, scopes, options } = job;
    const session = await createSession(entry, scopes, options);
    store.allow(entry.id, session.account.label, [{ ...client, allowed: true }]);
    if (signIns.get(key) === job) remove(signIns, key);
    prefer(entry, client.id, session.account.label);
    await requests.added(entry, [session]);
  }

  async function access(key, { entry, scopes, options, sessions, client }) {
    let session;
    if (entry.multiple) {
      session = await select(entry, client, scopes, sessions, options);
      if (!session) return;
    } else {
      const { label } = sessions[0].account;
      const allowed = await confirm(entry, client, label);
      if (allowed === undefined) return;
      store.allow(entry.id, label, [{ ...client, allowed }]);
      if (allowed) {
        session = sessions[0];
        requests.settled(entry, client.id, label);
      }
    }
    if (session) store.use(entry.id, session.account.label, { ...client, scopes: session.scopes });
    remove(accesses, key);
  }

  const requests = {
    signIn(entry, client, scopes, options) {
      const key = keyOf(entry, scopes, options);
      const job = signIns.get(key) ?? { entry, scopes, options, clients: [] };
      if (job.clients.some(other => other.client.id === client.id)) return;
      job.clients.push({ client, id: ++sequence });
      signIns.set(key, job);
      changed();
    },
    access(entry, client, scopes, options, sessions) {
      const key = keyOf(entry, scopes, options, client.id);
      if (accesses.has(key)) return;
      accesses.set(key, { entry, client, scopes, options, sessions, id: ++sequence });
      changed();
    },
    list: () => [
      ...[...signIns.values()].flatMap(({ entry, clients }) => clients.map(({ client, id }) =>
        ({ id, title: say`Sign in with ${entry.label} to use ${client.name} (1)` }))),
      ...[...accesses.values()].map(({ entry, client, id }) =>
        ({ id, access: true, title: say`Grant access to ${entry.label} for ${client.name}... (1)` })),
    ],
    async run(id) {
      for (const [key, job] of signIns) {
        const found = job.clients.find(client => client.id === id);
        if (!found) continue;
        try { return await signIn(key, job, found.client); }
        // An error of a provider can contain credentials.
        catch { return notify('Could not sign in with ' + job.entry.label + '.', 'warn'); }
      }
      for (const [key, job] of accesses) {
        if (job.id !== id) continue;
        try { return await access(key, job); }
        catch { return notify('Could not give ' + job.client.name + ' access to ' + job.entry.label + '.', 'warn'); }
      }
    },
    // A new session can be what somebody waits for, wherever it comes from.
    async added(entry, sessions) {
      for (const [key, job] of [...signIns]) {
        if (job.entry !== entry || !isChallenge(job.scopes) && !sessions.some(session => scopesMatch(session.scopes, job.scopes))) continue;
        const found = await sessionsFor(entry, job.scopes, { ...job.options, silent: true }).catch(() => []);
        if (found.length && signIns.get(key) === job) remove(signIns, key);
      }
    },
    removed(entry, sessions) {
      for (const [key, job] of [...accesses]) {
        if (job.entry !== entry) continue;
        job.sessions = job.sessions.filter(session => !sessions.some(gone => gone.id === session.id));
        if (!job.sessions.length) remove(accesses, key);
      }
    },
    // The extension got this account in another way.
    settled(entry, extension, label) {
      if (!store.isAllowed(entry.id, label, extension)) return;
      for (const [key, job] of [...accesses]) {
        if (job.entry === entry && job.client.id === extension &&
            job.sessions.some(session => session.account.label === label)) remove(accesses, key);
      }
    },
    clear(entry) {
      for (const map of [signIns, accesses]) {
        for (const [key, job] of [...map]) if (job.entry === entry) remove(map, key);
      }
    },
  };
  return requests;
}

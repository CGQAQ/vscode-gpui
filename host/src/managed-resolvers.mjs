// The extension host and workbench share one process. Keep resolver ownership
// and one-use grants here rather than passing them through extension arguments.
import { ManagedRemoteConnection } from 'vs/platform/remote/common/remoteAuthorityResolver.js';

const registrations = new Map();
const prefixPattern = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,79}$/;
let pending;

export function registerResolver(prefix, resolver, owner, register) {
  if (typeof prefix !== 'string' || !prefixPattern.test(prefix) || typeof resolver?.resolve !== 'function')
    throw new Error('Invalid remote resolver');
  const previous = registrations.get(prefix);
  previous?.dispose();
  const subscription = register();
  const row = { prefix, resolver, owner, dispose() {
    if (registrations.get(prefix) !== row) return;
    registrations.delete(prefix);
    subscription.dispose();
    if (pending?.registration === row) pending.cancel();
  } };
  registrations.set(prefix, row);
  return { dispose: row.dispose };
}

export function resolverOptions(extensions) {
  const items = new Map();
  for (const extension of extensions) {
    if (extension.isBuiltin || !extension.enabledApiProposals?.includes('resolvers')) continue;
    const owner = extension.identifier.value;
    const add = prefix => {
      if (prefixPattern.test(prefix)) items.set(owner + ':' + prefix, { owner, prefix });
    };
    for (const event of extension.activationEvents ?? []) {
      if (typeof event === 'string' && event.startsWith('onResolveRemoteAuthority:'))
        add(event.slice('onResolveRemoteAuthority:'.length));
    }
    for (const row of registrations.values()) if (row.owner === owner) add(row.prefix);
  }
  return [...items.values()];
}

export function approveResolver(job) {
  job.registration = registrations.get(job.prefix);
  if (job.registration && job.registration.owner !== job.owner) throw new Error('Resolver identity changed');
  pending = job;
}

export function releaseResolver(job) {
  if (pending !== job) return;
  pending = undefined;
  // Use the same disposal and unregistration path as a factory replacement.
  job.sockets?.setFactory(job.attempt, undefined);
}

// This local window only checks the transport. Do not apply remote workspace
// environment, credentials, trust, or tunnel factories as part of a check.
export async function resolveManaged(service, authority, attempt) {
  const job = pending;
  const live = () => job && pending === job && !job.source.token.isCancellationRequested &&
    job.authority === authority && job.attempt === attempt;
  if (!live()) throw new Error('No approved managed connection');
  try {
    const { authorityPrefix, resolver } = await service._activateAndGetResolver(authority);
    const row = registrations.get(authorityPrefix);
    if (!live() || !resolver || row?.resolver !== resolver || row.owner !== job.owner ||
        (job.registration && job.registration !== row)) throw new Error();
    job.registration = row;
    const result = await resolver.resolve(authority, { resolveAttempt: attempt });
    if (!live() || registrations.get(authorityPrefix) !== row || typeof result?.makeConnection !== 'function')
      throw new Error();
    const sockets = job.sockets = service._extHostManagedSockets;
    sockets.setFactory(attempt, async () => {
      if (!live()) throw new Error('Managed connection cancelled');
      try {
        const channel = await result.makeConnection();
        if (!live() || !['send', 'end', 'onDidReceiveMessage', 'onDidClose', 'onDidEnd']
          .every(k => typeof channel?.[k] === 'function')) {
          channel?.end?.();
          throw new Error();
        }
        let ended = false;
        const end = job.end = () => {
          if (ended) return;
          ended = true;
          try { channel.end(); } catch { /* Do not leak provider errors into the host log. */ }
        };
        return {
          end,
          send: data => channel.send(data),
          drain: () => channel.drain?.(),
          onDidReceiveMessage: f => channel.onDidReceiveMessage(f),
          onDidEnd: f => channel.onDidEnd(f),
          onDidClose: f => channel.onDidClose(error => {
            ended = true;
            f(error ? new Error('Managed channel closed') : undefined);
          }),
        };
      } catch {
        throw new Error('The resolver could not open a managed channel');
      }
    });
    return { type: 'ok', value: { authority: { authority, connectTo: new ManagedRemoteConnection(attempt) },
      options: {}, tunnelInformation: {} } };
  } catch {
    // Resolver errors can contain endpoint details, tokens or process output.
    return { type: 'error', error: { code: 'NotAvailable', message: 'Managed transport unavailable' } };
  }
}

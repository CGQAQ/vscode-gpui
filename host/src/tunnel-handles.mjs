import { own } from './apart/role.mjs';

// Both halves of RPC share this process. Keep the lease private even if
// an extension mutates its Tunnel or disposes it after the port was reused.
const leases = new Map(), ended = new Set();
let tell = () => {};

/** Other extension hosts have to hear when a lease ends. */
export function shareLeases(action) { tell = action; }

export const startLease = lease => leases.set(lease, undefined);
// Another host only knows a lease that the workbench gave it.
export const isLive = lease => own ? !!lease && !ended.has(lease) : leases.has(lease);
export function endLease(lease) {
  const dispose = leases.get(lease);
  leases.delete(lease);
  if (own) ended.add(lease);
  tell(lease);
  dispose?.();
}

export function extensionTunnel(Tunnel, dto, proxy) {
  if (!dto || !isLive(dto.lease)) return;
  const { remoteAddress, localAddress, lease, protocol, privacy } = dto;
  const handle = new Tunnel({ ...remoteAddress }, localAddress, () => {
    if (!leases.delete(lease)) return Promise.resolve();
    return proxy.$closeTunnel({ ...remoteAddress, lease });
  });
  leases.set(lease, handle.dispose.bind(handle));
  return Object.assign(handle, { public: false, privacy, protocol });
}

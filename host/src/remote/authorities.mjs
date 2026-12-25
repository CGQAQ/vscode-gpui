// The way to the other computer that has the folder of this window. Only the
// extension that knows it can say where its server listens.
import { RemoteAuthorityResolverErrorCode, RemoteConnectionType } from 'vs/platform/remote/common/remoteAuthorityResolver.js';

let own;

/** Whether the window has a folder there. An extension can't ask for others. */
export const isOwn = authority => own !== undefined && authority === own;

export function createAuthority({ authority, ext, send }) {
  own = authority;
  return async function resolve({ attempt, authority }) {
    const answer = value => send({ type: 'authority', attempt, ...value });
    const fail = (code, text) => answer({ error: { code, text } });
    if (!isOwn(authority)) return fail(RemoteAuthorityResolverErrorCode.InvalidAuthority, `${authority} is not the computer of this window.`);
    try {
      const { type, value, error } = await ext.ExtHostExtensionService.$resolveAuthority(authority, attempt);
      if (type !== 'ok') return fail(error.code, error.message || 'The extension could not find the server.');
      const { connectTo, connectionToken: token } = value.authority;
      if (connectTo.type !== RemoteConnectionType.WebSocket) {
        return fail(RemoteAuthorityResolverErrorCode.NotAvailable, "This extension uses a kind of connection that doesn't work yet.");
      }
      answer({ host: connectTo.host, port: connectTo.port, token });
    } catch (error) {
      fail(RemoteAuthorityResolverErrorCode.Unknown, error?.message || String(error));
    }
  };
}

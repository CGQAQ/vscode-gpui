// The way to the other computer that has the folder of this window. Only the
// extension that knows it can say where its server listens.
import { RemoteAuthorityResolverErrorCode, RemoteConnectionType } from 'vs/platform/remote/common/remoteAuthorityResolver.js';

let own;

/** Whether the window has a folder there. An extension can't ask for others. */
export const isOwn = authority => own !== undefined && authority === own;

/** The computer of this window, if it is another one. */
export const ownAuthority = () => own;

export function createAuthority({ authority, ext, labels, pipes, send }) {
  own = authority;
  if (own !== undefined) {
    let last;
    const tell = () => {
      const name = labels.place(own);
      if (name !== last) send({ type: 'authorityName', name: last = name });
    };
    labels.onDidChange(tell);
    tell();
  }
  return async function resolve({ attempt, authority }) {
    const answer = value => send({ type: 'authority', attempt, ...value });
    // An extension that has told the user itself says so in the detail.
    const fail = (code, text, detail) => answer({ error: { code, text, ...detail === true && { handled: true } } });
    if (!isOwn(authority)) return fail(RemoteAuthorityResolverErrorCode.InvalidAuthority, `${authority} is not the computer of this window.`);
    try {
      const { type, value, error } = await ext.ExtHostExtensionService.$resolveAuthority(authority, attempt);
      if (type !== 'ok') return fail(error.code, error.message || 'The extension could not find the server.', error.detail);
      const { connectTo, connectionToken: token } = value.authority;
      if (connectTo.type === RemoteConnectionType.Managed) return answer({ pipe: await pipes.serve(connectTo.id), token });
      answer({ host: connectTo.host, port: connectTo.port, token });
    } catch (error) {
      fail(RemoteAuthorityResolverErrorCode.Unknown, error?.message || String(error));
    }
  };
}

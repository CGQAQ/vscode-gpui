// The way to the other computer that has the folder of this window. Only the
// extension that knows it can say where its server listens.
import { URI } from 'vs/base/common/uri.js';
import { RemoteAuthorityResolverErrorCode, RemoteConnectionType } from 'vs/platform/remote/common/remoteAuthorityResolver.js';

let own, first;
const provided = new Set();

/**
 * Extensions provide the folders with these addresses. All files with the same
 * schemes belong to the window. `alone` says that it has no other folders.
 */
export function provides(addresses, alone = false) {
  const schemes = addresses.map(address => URI.parse(address, true).scheme);
  first = alone ? schemes[0] : undefined;
  for (const scheme of schemes) provided.add(scheme);
}

/** The scheme of the first folder in this window, if extensions provide them all. */
export const ownScheme = () => first;

/** Whether `text` is the address of a file, which the window doesn't find on this computer. */
export const isAddress = text => !!text && (text.startsWith('vscode-remote://') || (provided.size > 0 && provided.has(text.slice(0, text.indexOf(':')))));

/** Whether the window has a folder there. An extension can't ask for others. */
export const isOwn = authority => own !== undefined && authority === own;

/** Whether a file lies on the computer of this window, while that is another one, or in the folder of an extension. */
export const isThere = uri => uri?.scheme === 'vscode-remote' ? isOwn(uri.authority) : provided.has(uri?.scheme);

/** The computer of this window, if it is another one. */
export const ownAuthority = () => own;

/** How to read a file over there by its address. Everything else is nothing. */
export function farFile(path, files) {
  const uri = isAddress(path) ? URI.parse(path, true) : undefined;
  if (!isThere(uri)) return;
  return {
    async read(size) { return Buffer.from((await files.readFile(uri, { limits: { size } })).value.buffer); },
    watch(changed) {
      const watching = files.watch(uri, { recursive: false, excludes: [] });
      const hearing = files.onDidFilesChange(event => { if (event.contains(uri)) changed(); });
      return () => { watching.dispose(); hearing.dispose(); };
    },
  };
}

export function createAuthority({ authority, ext, labels, pipes, send }) {
  own = authority;
  let place, ports;
  if (own !== undefined) {
    let last;
    const tell = () => {
      const name = labels.place(own);
      if (name !== last) send({ type: 'authorityName', name: last = name });
    };
    labels.onDidChange(tell);
    tell();
  }
  async function find(attempt) {
    // An extension that has told the user itself says so in the detail.
    const fail = (code, text, detail) => ({ error: { code, text, ...detail === true && { handled: true } } });
    try {
      const { type, value, error } = await ext.ExtHostExtensionService.$resolveAuthority(own, attempt);
      if (type !== 'ok') return fail(error.code, error.message || 'The extension could not find the server.', error.detail);
      const { connectTo, connectionToken: token } = value.authority;
      ports = value.tunnelInformation;
      if (connectTo.type === RemoteConnectionType.Managed) return { pipe: await pipes.serve(connectTo.id), token };
      return { host: connectTo.host, port: connectTo.port, token };
    } catch (error) {
      return fail(RemoteAuthorityResolverErrorCode.Unknown, error?.message || String(error));
    }
  }
  // Two questions at once could open two tunnels.
  let asking;
  const ask = attempt => asking ??= find(attempt).then(value => {
    if (!value.error) place = value;
    return value;
  }).finally(() => { asking = undefined; });

  async function resolve({ attempt, authority }) {
    const text = `${authority} is not the computer of this window.`;
    const value = isOwn(authority) ? await ask(attempt) : { error: { code: RemoteAuthorityResolverErrorCode.InvalidAuthority, text } };
    send({ type: 'authority', attempt, ...value });
  }
  return {
    resolve,
    /** The ports that the extension has forwarded by itself, and what it can do with others. */
    ports: () => ports,
    /** Where the server listens. The link to the files asks again after a loss. A new extension host asks once, because the link may still be fine. */
    async place() {
      if (place && !asking) return place;
      const { error, ...found } = await ask(1);
      if (error) throw new Error(error.text);
      return found;
    },
  };
}

// Some proxies let nobody through without a sign-in. The window asks for it
// once and answers here, for its own requests and for those of extensions.

/** VS Code's lookup doesn't say how a proxy is reached. One of them for each
 * proxy knows it, and also whether the proxy takes a password. */
export function lookupForEachProxy(createLookup, workspace, log) {
  const lookups = new Map();
  function create({ protocol, hostname, port }) {
    const secure = protocol === 'https:';
    const place = { secure, host: hostname.toLowerCase(), port: Number(port || (secure ? 443 : 80)) };
    let password = false, given = false;
    return createLookup({
      log,
      onDidRequestAuthentication(offers) { password = offers.some(offer => /^Basic( |$)/i.test(offer)); },
      lookupKerberosAuthorization: () => workspace.lookupKerberosAuthorization({ ...place, password }),
      async lookupAuthorization({ attempt }) {
        // It counts questions without an answer as well.
        const answer = await workspace.lookupAuthorization({ ...place, tries: given ? attempt - 1 : 0 });
        given = !!answer;
        return answer;
      },
    });
  }
  return async (proxy, offers, state) => {
    const url = URL.parse(proxy);
    if (!url?.hostname || !['http:', 'https:'].includes(url.protocol)) return;
    // Its address can have a name and a password of its own.
    const key = url.origin;
    if (!lookups.has(key)) lookups.set(key, create(url));
    return lookups.get(key)(key, offers, state);
  };
}

/** A service whose hosts can ask the window. `computer` is where the folder is, if not here. */
export function withSignIns(service, request, computer) {
  const ask = async message => {
    const { ok, value } = await request(message);
    return ok ? value : undefined;
  };
  return {
    ...service,
    $lookupAuthorization: ({ secure, host, port, tries }) => ask({ type: 'proxySignIn', secure, host, port, tries }),
    $lookupKerberosAuthorization: ({ secure, host, port, password }) =>
      ask({ type: 'proxyAccount', secure, host, port, password }),
    // The host over there is VS Code's own and says less. It never gets what
    // the user has typed for this computer, or a proof who the user is here.
    there: {
      ...service,
      $lookupAuthorization: ({ host, port, attempt }) =>
        ask({ type: 'proxySignIn', on: computer, secure: false, host, port, tries: attempt - 1 }),
      $lookupKerberosAuthorization: async () => undefined,
    },
  };
}

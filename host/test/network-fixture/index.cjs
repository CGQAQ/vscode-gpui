const { createRequire } = require('node:module');
const v = require('vscode');

exports.activate = () => v.commands.registerCommand('test.network', async (op, arg) => {
  const proxy = globalThis.testProxy;
  let result;
  if (op === 'pac') {
    result = await Promise.all(arg.map(url => proxy.$resolveProxy(url)));
  } else if (op === 'agent') {
    // The pinned host installs this resolver for extensions. Never return
    // its authenticated URL; only the public PAC result and its source.
    // Resolve it like the launched host. Node caches modules by exact path,
    // which spells a Windows drive differently for an extension.
    const agent = createRequire(process.argv[1])('@vscode/proxy-agent');
    result = await Promise.all(arg.map(async url => {
      const { result, source } = await agent.resolveProxyByURL(url);
      return { result, source };
    }));
  } else if (op === 'settings') {
    for (const [key, value] of Object.entries(arg)) {
      await v.workspace.getConfiguration('http').update(key, value, v.ConfigurationTarget.Global);
    }
    result = true;
  } else if (op === 'certs') {
    const { X509Certificate } = require('node:crypto');
    const certs = await proxy.$loadCertificates();
    result = { count: certs.length, valid: certs.every(pem =>
      pem.startsWith('-----BEGIN CERTIFICATE-----') && new X509Certificate(pem).validToDate > Date.now()) };
  } else if (op === 'fetch') {
    if (!globalThis.offlineFetch || globalThis.__vscodeOriginalFetch !== globalThis.offlineFetch) {
      throw new Error('Network probe requires the offline transport');
    }
    const get = async init => {
      try { return await (await fetch(arg, init)).text(); }
      catch (error) { return error.name; }
    };
    // Count calls made by the real fetch adapter without substituting answers.
    const [resolve, load] = [proxy.$resolveProxy, proxy.$loadCertificates];
    const calls = { resolve: 0, load: 0 };
    proxy.$resolveProxy = url => { calls.resolve++; return resolve(url); };
    proxy.$loadCertificates = () => { calls.load++; return load(); };
    try {
      const responses = [await get(), await get({ signal: AbortSignal.abort() }), await get({ headers: { fail: '1' } })];
      result = { responses, calls };
    } finally {
      proxy.$resolveProxy = resolve;
      proxy.$loadCertificates = load;
    }
  } else if (op === 'external') {
    const handler = v.window.registerUriHandler({ handleUri() {} });
    try {
      result = await Promise.all(arg.map(async value => {
        try { return (await v.env.asExternalUri(v.Uri.parse(value))).toString(true); }
        catch { return null; }
      }));
    } finally { handler.dispose(); }
  }
  await v.window.showInformationMessage(JSON.stringify(result));
});

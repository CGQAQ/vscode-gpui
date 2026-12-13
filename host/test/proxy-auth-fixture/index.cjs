const v = require('vscode');
const https = require('https');

exports.activate = () => {
  let active;
  return v.commands.registerCommand('test.proxyAuth', async (op = 'fetch', mode = 'basic') => {
    const report = value => v.window.showInformationMessage(JSON.stringify(value));
    const fixture = globalThis.offlineProxy;
    if (!fixture) throw new Error('Only run with the offline proxy fixture');
    if (op === 'cancel') return active?.abort();
    if (op === 'settings') {
      await v.workspace.getConfiguration('http').update('proxy', mode, v.ConfigurationTarget.Global);
      return report('changed');
    }
    if (op === 'allow') {
      try {
        await v.workspace.getConfiguration('http').update('proxyKerberosAllowedProxies', [mode], v.ConfigurationTarget.Global);
        return report(false);
      } catch { return report(true); }
    }
    if (op === 'forge') {
      return report(undefined === await globalThis.testProxy.$lookupKerberosAuthorization('https://relay.invalid:8443'));
    }
    if (op === 'spoof') {
      const result = await globalThis.testProxy.$lookupAuthorization({
        host: 'relay.invalid', port: 8443, scheme: 'basic', isProxy: true, realm: 'untrusted', attempt: 1,
      });
      return report(result === undefined);
    }
    fixture.mode = mode;
    fixture.calls = [];
    active = new AbortController();
    const target = 'https://service.invalid/private-path?private-query';
    const signal = active.signal;
    if (op === 'https' || op === 'host-alias') {
      await new Promise(resolve => {
        const req = op === 'host-alias' ? https.request(target, { signal, host: 'ignored.invalid' }) : https.get(target, { signal });
        if (op === 'host-alias') req.end();
        req.once('socket', () => { req.destroy(); resolve(); });
        req.once('error', resolve);
      });
    } else {
      const init = { signal };
      if (op === 'custom') init.dispatcher = {};
      if (op === 'post') init.method = 'POST';
      if (op === 'authenticated') init.headers = { Authorization: 'not-for-retry' };
      if (op === 'iterable') init.headers = [['Authorization', 'not-for-retry']][Symbol.iterator]();
      const response = await fetch(target, init).catch(() => {});
      if (op === 'iterable') return report({ calls: fixture.calls, kept: fixture.kept });
      if (op === 'stream') {
        report('headers');
        try { await response.text(); return report('unexpected body'); }
        catch { return report(fixture.destroyed ? 'aborted and destroyed' : 'not destroyed'); }
      }
    }
    if (op === 'native') {
      const verified = fixture.calls.length === 2 && fixture.calls.every(c => c.proxy === 'https://relay.invalid:8443')
        && fixture.calls[0].approved === null && fixture.calls[1].approved === true;
      return report(verified ? 'one approved proxy retry' : 'unexpected proxy retry');
    }
    return report(fixture.calls);
  });
};

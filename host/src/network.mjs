import { createRequire } from 'node:module';
import { createProxyResolver, loadSystemCertificates } from '@vscode/proxy-agent';
import { NullLogService } from 'vs/platform/log/common/log.js';

// Mirror Code - OSS's local application defaults. The extension host installs
// its own http, https, fetch, TLS and WebSocket patches using these settings.
export const networkDefaults = {
  'http.proxy': '',
  'http.noProxy': [],
  'http.proxySupport': 'override',
  'http.proxyStrictSSL': true,
  'http.systemCertificates': true,
  'http.systemCertificatesNode': true,
  'http.experimental.systemCertificatesV2': false,
  'http.fetchAdditionalSupport': true,
  'http.webSocketAdditionalSupport': true,
  'http.experimental.networkInterfaceCheckInterval': 300,
};

// The agent also has a separate DEBUG logger which emits authenticated
// URLs even with the workbench logger off. Silence only proxy namespaces
// in this process and preserve the user's environment for child processes.
export function quietProxies() {
  const debugSetting = process.env.DEBUG;
  if (!debugSetting) return;
  const debug = createRequire(import.meta.resolve('@vscode/proxy-agent'))('debug');
  debug.enable(debugSetting + ',-pac-proxy-agent,-http-proxy-agent,-https-proxy-agent,-socks-proxy-agent');
  process.env.DEBUG = debugSetting;
}

/** `ofSystem` tells the proxy that the system has for an address. */
export function workspaceNetwork(configuration, ofSystem) {
  // Never let a folder, workspace or extension default redirect requests.
  const setting = key => configuration.policy.getValue(key) ?? configuration.userLocal.getValue(key) ?? networkDefaults[key];
  const log = new NullLogService();
  quietProxies();
  // Use the same PAC formatting and bypass rules as the pinned Node host.
  // The system is the last to be asked, as in VS Code.
  const resolver = createProxyResolver({
    env: process.env, log,
    isUseHostProxyEnabled: () => true,
    resolveProxy: ofSystem,
    loadSystemCertificatesFromNode: () => false,
    getProxyURL() {
      const proxy = setting('http.proxy');
      return typeof proxy === 'string' ? proxy : '';
    },
    getNoProxyConfig() {
      const bypass = setting('http.noProxy');
      return Array.isArray(bypass) ? bypass.filter(item => typeof item === 'string') : [];
    },
  });

  return {
    async $resolveProxy(url) {
      const target = typeof url === 'string' && URL.parse(url);
      if (!target || !target.hostname || !['http:', 'https:', 'ws:', 'wss:'].includes(target.protocol)) return;
      if (setting('http.proxySupport') === 'off') return 'DIRECT';
      if (target.protocol === 'ws:') target.protocol = 'http:';
      if (target.protocol === 'wss:') target.protocol = 'https:';
      // Only the origin participates in matching. The PAC result omits
      // credentials, unlike the actual URL consumed by the Node agent.
      return (await resolver.resolveProxyByURL(target.origin)).result;
    },
    async $loadCertificates() {
      if (!setting('http.systemCertificates')) return [];
      return loadSystemCertificates({
        log, loadSystemCertificatesFromNode: () => setting('http.systemCertificatesNode') !== false,
      });
    },
  };
}

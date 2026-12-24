// Which addresses on the web may be asked for a schema.
const v = require('vscode');

const setting = 'json.schemaDownload.trustedDomains';

/** The address that is really asked for this URI. */
const requestUrl = uri => new URL(uri.toString(true));

function parts(uri) {
  if (!['http', 'https'].includes(uri.scheme)) return uri;
  const { protocol, host, pathname } = requestUrl(uri);
  return { scheme: protocol.slice(0, -1), authority: host, path: pathname };
}

function fits(url, pattern) {
  if (url.scheme !== pattern.scheme) return false;
  const host = url.authority.toLowerCase(), wanted = pattern.authority.toLowerCase();
  const domain = wanted.startsWith('*.') && wanted.slice(2);
  if (host !== wanted && !(domain && (host === domain || host.endsWith('.' + domain)))) return false;
  const { path } = pattern;
  return !path || path === '/' || url.path === path || url.path.startsWith(path.endsWith('/') ? path : path + '/');
}

const local = /^((.+\.)?localhost|127\.0\.0\.1|\[::1\])(:\d+)?$/i;

/** The first pattern that fits decides. This computer is always trusted. */
function matches(url, domains) {
  const place = { scheme: url.protocol.slice(0, -1), authority: url.host, path: url.pathname };
  if (local.test(place.authority)) return true;
  for (const [pattern, trusted] of Object.entries(domains ?? {})) {
    if (!pattern.trim()) continue;
    if (pattern === '*') return trusted;
    try {
      if (fits(place, parts(v.Uri.parse(pattern)))) return trusted;
    } catch { /* Not an address. */ }
  }
  return false;
}

async function trust(name) {
  const config = v.workspace.getConfiguration();
  const domains = config.get(setting, {});
  if (domains[name] === true) return;
  const all = Object.entries({ ...domains, [name]: true }).sort(([a], [b]) => a.localeCompare(b));
  await config.update(setting, Object.fromEntries(all), true);
}

/** Let the user choose what to trust. */
async function configure(address) {
  const show = () => v.commands.executeCommand('workbench.action.openSettings', setting);
  const items = [];
  const row = (label, description, name) => items.push({ label, description, async run() {
    await trust(name);
    await show();
  } });
  try {
    const { scheme, authority } = v.Uri.parse(address);
    const domain = scheme + '://' + authority;
    row('Trust Domain: ' + domain, 'Allow all schemas from this domain', domain);
    row('Trust URI: ' + address, 'Allow only this specific schema', address);
  } catch { /* Only the setting helps then. */ }
  items.push({ label: 'Configure Setting', description: 'Open settings editor', run: show });
  const chosen = await v.window.showQuickPick(items, { placeHolder: 'Select how to configure trusted schema domains' });
  await chosen?.run();
}

module.exports = { setting, requestUrl, matches, configure, local };

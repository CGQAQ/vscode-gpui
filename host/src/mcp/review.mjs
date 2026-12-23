// Review one extension definition, without consulting mcp.json, stores or
// shell configuration. Recheck policy and identities after each user prompt.
import { constants } from 'node:fs';
import { access, realpath, stat } from 'node:fs/promises';
import { basename, delimiter, dirname } from 'node:path';
import { executables, localPath, resolveLocal, sameCommand } from './paths.mjs';
import { URI } from 'vs/base/common/uri.js';
import { checkMcpServerAllowed, getMcpServerMatchers, McpServerAllowResult } from 'vs/platform/mcp/common/allowedMcpServers.js';
import { hasEnvVarReferences } from 'vs/platform/mcp/common/envVarResolution.js';
import { McpServerTransportType as Transport } from 'vs/workbench/contrib/mcp/common/mcpTypes.js';
import { isWithin } from '../workspace.mjs';

export function check(condition) {
  if (!condition) throw new Error('MCP inspection rejected.');
}
export const printable = (s, limit = 96) => typeof s === 'string' && s.length <= limit && s.isWellFormed() &&
  !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(s);

function endpoint(launch) {
  const uri = URI.revive(launch.uri);
  check(!uri.query && !uri.fragment && printable(uri.authority, 256) && !/[@\\%]/.test(uri.authority));
  const url = new URL(uri.toString(true));
  check(printable(url.href, 512) && !url.username && !url.password && !url.search && !url.hash);
  check(url.protocol === 'https:' || (url.protocol === 'http:' && ['127.0.0.1', '[::1]'].includes(url.hostname)));
  return url;
}

// The proposed change event is multicast to *other* extensions. Keep names,
// transport kinds and origins, never arguments, directories, headers or env.
export function publicDefinition({ label, id, cacheNonce, launch }) {
  const type = launch.type;
  return { id, label, cacheNonce: /^[\w.-]{1,64}$/.test(cacheNonce) ? cacheNonce : '$$NONE',
    launch: type === Transport.HTTP
      ? { type, uri: URI.parse(endpoint(launch).origin), headers: [] }
      : { type, command: basename(launch.command), args: [], env: {} },
  };
}

async function policy(api, configuration, identity) {
  // A more local setting may restrict, but cannot override a user/policy denial.
  for (const layer of [configuration.policy, configuration.userLocal, configuration.workspace]) {
    if (!layer) continue;
    const access = layer.getValue('chat.mcp.access');
    check(access == null || access === 'all');
    const allow = getMcpServerMatchers(layer.getValue('chat.mcp.allowedServers'));
    const deny = getMcpServerMatchers(layer.getValue('chat.mcp.deniedServers'));
    const values = [...(allow ?? []), ...(deny ?? [])].flatMap(entry =>
      entry.serverCommand ?? (entry.serverUrl ? [entry.serverUrl] : [])).filter(value => hasEnvVarReferences(value));
    check(!values.length || layer !== configuration.workspace);
    const policyValues = values.length ? await api.$resolveMcpPolicyVariables(values) : undefined;
    check(checkMcpServerAllowed(allow, deny, { ...identity, policyValues }) === McpServerAllowResult.Allowed);
    // The pinned matcher compares commands exactly. Allow entries keep that.
    check(!identity.command || !deny?.some(({ serverCommand }) => serverCommand &&
      sameCommand(serverCommand.map(value => policyValues?.[value] ?? value), identity.command)));
  }
}

const windows = process.platform === 'win32';
async function canonical(path) {
  check(localPath(path));
  const file = await realpath(path);
  check(localPath(file));
  return file;
}
async function executable(command) {
  check(printable(command, 512) && command.trim());
  for (const path of executables(command, process.env.PATH || '')) {
    try {
      const file = await canonical(path);
      await access(file, constants.X_OK);
      if ((await stat(file)).isFile() && (!windows || file.toLowerCase().endsWith('.exe'))) return file;
    } catch { /* Continue through absolute local PATH entries only. */ }
  }
  check(false);
}
async function identity(candidate, directory) {
  const path = await canonical(candidate);
  const entry = await stat(path, { bigint: true });
  check(directory ? entry.isDirectory() : entry.isFile());
  return [path, entry.dev, entry.ino, ...(directory ? [] : [entry.size, entry.mtimeNs, entry.ctimeNs])].join('\0');
}

async function stdio(root, launch) {
  check(!launch.envFile && !launch.sandbox && Array.isArray(launch.args) && launch.args.length <= 32);
  const type = Transport.Stdio;
  const command = await executable(launch.command);
  const args = launch.args;
  check(args.every(arg => printable(arg, 512) && !/^(?:--?)?(?:password|passwd|token|secret|api[-_]?key|access[-_]?token|authorization)(?:[=:]|$)/i.test(arg)));
  const directory = resolveLocal(root, launch.cwd ?? '.');
  const cwd = await canonical(directory);
  check(isWithin(root, cwd) && printable(cwd, 512) && printable(command, 512));
  const files = [[directory, true], [command, false]];
  for (const arg of args) {
    if (!arg.startsWith('-') && /\.(?:[cm]?js|ts|py|rb|sh|jar|exe|ps1)$/i.test(arg)) files.push([resolveLocal(cwd, arg), false]);
  }
  const snapshot = () => Promise.all(files.map(([path, dir]) => identity(path, dir)));
  const before = await snapshot();
  const env = { PATH: [dirname(command), ...(windows ? [] : ['/usr/bin', '/bin'])].join(delimiter) };
  if (windows) env.SystemRoot = process.env.SystemRoot;
  const keys = Object.keys(launch.env ?? {});
  check(keys.length <= 32);
  for (const key of keys) {
    const value = launch.env[key];
    check(/^[A-Za-z_][A-Za-z0-9_]{0,63}$/.test(key) &&
      !/^(?:(?:DYLD|LD|NODE|BASH|GIT|PYTHON|RUBY|PERL|NPM|ELECTRON|VSCODE|CODE_GPUI)|(?:PATH|HOME|SHELL|ENV|SYSTEMROOT|COMSPEC|PATHEXT|USERPROFILE)$)/i.test(key));
    check(value === null || Number.isFinite(value) || (typeof value === 'string' && value.length <= 8192 && !value.includes('\0')));
    if (value !== null) env[key] = String(value);
  }
  return {
    launch: { type, command, args, cwd, env },
    description: [ 'This runs a program with your account permissions. It can read and change files and use the network.',
      'Executable ' + JSON.stringify(command), 'Arguments ' + JSON.stringify(args), 'Directory ' + JSON.stringify(cwd),
      'Environment ' + Object.keys(env).join(', ') + '. Extension values are hidden and may change program behavior. No inherited environment.' ],
    async recheck() {
      check(await executable(launch.command) === command && await canonical(directory) === cwd);
      const after = await snapshot();
      check(before.every((value, i) => value === after[i]));
    },
  };
}

function http(launch) {
  const url = endpoint(launch);
  const { type, headers, authentication } = launch;
  check(!launch.oauth && Array.isArray(headers) && headers.length <= 24);
  const names = new Set();
  for (const [key, value] of headers) {
    check(/^[a-z0-9-]{1,64}$/i.test(key) && typeof value === 'string' && /^[\x20-\x7e]{0,8192}$/.test(value));
    if (key.toLowerCase() === 'authorization') check(!authentication && url.protocol === 'https:');
    check(!/^(?:host|cookie|content-.*|connection|proxy-.*|transfer-encoding|mcp-.*|upgrade|origin|referer|accept)$/i.test(key));
    check(!names.has(key.toLowerCase()));
    names.add(key.toLowerCase());
  }
  if (authentication) {
    const { providerId, scopes } = authentication;
    check(url.protocol === 'https:' && /^[\w.-]{1,64}$/.test(providerId) && Array.isArray(scopes) && scopes.length <= 12);
    check(scopes.every(scope => printable(scope, 96) && scope.trim()));
  }
  return { endpoint: url.href, launch: { type, uri: URI.parse(url.href), headers, authentication },
    description: [ 'This contacts a server and shares your network address, client version and the extension headers.',
      'Endpoint ' + url.href, 'Headers ' + ([...names].join(', ') || '(none)') + '. Values are hidden and may include credentials.',
      ...(authentication ? ['Account provider ' + authentication.providerId + ' requires separate approval.'] : []) ],
  };
}

export async function review(api, configuration, folder, label, launch) {
  check(launch && [Transport.HTTP, Transport.Stdio].includes(launch.type));
  const root = await canonical(folder.uri.fsPath);
  if (launch.type === Transport.Stdio) {
    const variables = JSON.stringify(launch).match(/\$\{[^}]*\}/g);
    if (variables) {
      check(variables.every(v => /^\$\{workspaceFolder(?:Basename)?\}$/.test(v)));
      launch = await api.$substituteVariables(folder.uri, launch);
    }
  }
  check(!JSON.stringify(launch).includes('$' + '{'));
  const item = launch.type === Transport.HTTP ? http(launch) : await stdio(root, launch);
  const details = item.description.join('\n');
  check(details.length <= 1600);
  async function verify() {
    check(await canonical(folder.uri.fsPath) === root);
    await item.recheck?.();
    const command = item.endpoint ? undefined : [item.launch.command, ...item.launch.args];
    await policy(api, configuration, { name: label, command, url: item.endpoint });
    if (command && launch.command !== item.launch.command) {
      await policy(api, configuration, { name: label, command: [launch.command, ...launch.args] });
    }
  }
  await verify();
  return { ...item, details, verify };
}

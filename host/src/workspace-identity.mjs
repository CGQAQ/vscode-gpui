import { raceCancellation, raceTimeout } from 'vs/base/common/async.js';
import { CancellationToken, CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { EditSessionIdentityMatch as Match } from 'vs/platform/workspace/common/editSessions.js';
import { say } from './words.mjs';
import { containingFolder } from './workspace.mjs';

const copy = 'workbench.action.copyCanonicalUri';
const compare = 'workbench.action.compareEditSessionIdentities';
const timeout = 20_000;
const unsafe = /[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/;

// Treat the provider response as untrusted data. It can only be previewed
// and copied after approval, never opened or used to confer workspace trust.
function canonicalText(result, target) {
  if (!result || result.scheme !== target) return;
  const { authority = '', path = '', query = '', fragment = '' } = result;
  if ([authority, path, query, fragment].some(s => typeof s !== 'string' || !s.isWellFormed() || unsafe.test(s)) ||
      /[@\\/?#\s]/.test(authority) || (!path && !authority)) return;
  const uri = URI.from({ scheme: target, authority, path, query, fragment }, true);
  if (target === 'http' || target === 'https') {
    const parsed = URL.parse(uri.toString(true));
    if (!authority || !parsed || parsed.username || parsed.password) return;
  }
  const text = uri.toString();
  if (text.length <= 4096) return text;
}

export function createWorkspaceIdentity({ ext, extensions, workspace, activeFile, activate, trusted, request, send, ui }) {
  const api = ext.ExtHostWorkspace;
  const canonical = new Map(), sessions = new Map();
  const commands = [];
  const supports = proposal => extensions.some(e => e.enabledApiProposals?.includes(proposal));
  if (supports('canonicalUriProvider')) commands.push({ id: copy, title: 'Workspace: Copy Canonical URI...' });
  if (supports('editSessionIdentityProvider')) commands.push({ id: compare, title: 'Workspace: Compare Edit Session Identities...' });
  let pending;
  function cancel() {
    pending?.source.cancel();
    pending = undefined;
  }
  function register(providers, handle, scheme) {
    const old = providers.get(scheme);
    if (old && old === pending?.provider) cancel();
    providers.set(scheme, { handle });
  }
  function unregister(providers, handle) {
    for (const [scheme, provider] of providers) {
      if (provider.handle !== handle) continue;
      if (provider === pending?.provider) cancel();
      providers.delete(scheme);
      return;
    }
  }

  async function run(id) {
    cancel();
    const job = pending = { source: new CancellationTokenSource() };
    const { token } = job.source;
    const message = (text, level = 'warn') => {
      if (!token.isCancellationRequested) send({ type: 'message', level, text });
    };
    async function call(promise) {
      return raceTimeout(raceCancellation(promise, token), timeout, () => {
        message('The workspace identity provider timed out.');
        job.source.cancel();
      });
    }
    async function check(uri) {
      if (token.isCancellationRequested) return false;
      if (!await trusted(uri)) {
        message('The selected resource is no longer trusted.');
        return false;
      }
      return !token.isCancellationRequested;
    }
    async function select(title, includeEditor) {
      const choices = workspace.folders.map(({ uri, name }) => ({ uri, name }));
      const file = includeEditor && activeFile();
      if (file && containingFolder(workspace.folders, file)) choices.unshift({ uri: URI.file(file), name: say('Active File') });
      const reply = await request({ type: 'pick', title, placeholder: 'Choose a local workspace resource',
        items: choices.map(({ uri, name }, handle) => ({ handle, label: name, description: uri.fsPath })),
        options: { active: 0, matchDescription: true },
      }, token);
      if (reply.ok && Number.isSafeInteger(reply.value)) return choices[reply.value]?.uri;
    }
    async function confirm(title, detail, action) {
      return await ui.modalMessage('info', title, detail, [
        { handle: 0, title: action }, { handle: 1, title: say('Cancel'), isCloseAffordance: true },
      ], token) === 0;
    }
    async function capture(uri) {
      if (!await check(uri)) return;
      // The pinned RPC declares the token before the timeout. The transport
      // only forwards cancellation for a final token, so send it separately.
      await call(api.$onWillCreateEditSessionIdentity(uri, CancellationToken.None, timeout, token));
      if (!await check(uri)) return;
      const value = await call(api.$getEditSessionIdentifier(uri, token));
      if (typeof value === 'string' && value.length) return value;
      message('The extension could not identify this folder.');
    }

    try {
      const isCopy = id === copy;
      const first = await select(isCopy ? 'Copy Canonical URI' : 'Select a folder to identify', isCopy);
      if (!first || token.isCancellationRequested) return;
      let target;
      if (isCopy) {
        const scheme = await request({ type: 'pick', title: 'Canonical URI', placeholder: 'Enter a target scheme',
          initialValue: 'https', options: { prompt: 'Target URI scheme, without a colon' } }, token);
        if (!scheme.ok || token.isCancellationRequested) return;
        target = typeof scheme.value === 'string' && scheme.value.trim().toLowerCase();
        if (!target || !/^[a-z][a-z0-9+.\-]*$/.test(target) || ['command', 'javascript', 'data', 'vbscript'].includes(target)) {
          return message('Choose a valid, non-executable URI scheme.');
        }
        if (!await confirm('Ask the extension for a canonical URI?',
          first.fsPath + '\nTarget scheme: ' + target + '\nYou can review the URI before copying it.', 'Request URI')) return;
      } else if (!await confirm('Compare edit session identities?',
        first.fsPath + '\nExtensions can prepare and identify this folder and the one you choose next. ' +
        'The workbench keeps the identities only for this comparison.', say('Compare'))) return;
      if (!await check(first)) return;

      await call(activate('onCommand:' + id));
      if (token.isCancellationRequested) return;
      if (!isCopy && !sessions.has(first.scheme)) await call(activate('onEditSession:' + first.scheme));
      if (token.isCancellationRequested) return;
      job.provider = (isCopy ? canonical : sessions).get(first.scheme);
      if (!job.provider) return message('No extension provides this identity for local files.');

      if (isCopy) {
        if (!await check(first)) return;
        const result = await call(api.$provideCanonicalUri(first, target, token));
        if (token.isCancellationRequested) return;
        const text = canonicalText(result, target);
        if (!text) return message('The extension returned no usable canonical URI for this scheme.');
        if (!await check(first) || !await confirm('Copy this canonical URI?', text, say('Copy URI')) || !await check(first)) return;
        const reply = await ui.writeClipboard(text, token);
        if (reply.ok) message('Copied canonical URI.', 'info');
        return;
      }

      // Keep the opaque IDs local to this operation. Neither the caller nor
      // the native UI needs the values, which may include private remotes.
      const baseline = await capture(first);
      if (!baseline || token.isCancellationRequested) return;
      const second = await select('Compare another folder, or select the same folder after a change');
      if (!second || !await check(first)) return;
      const current = await capture(second);
      if (!current || !await check(first) || !await check(second)) return;
      const match = current === baseline ? Match.Complete
        : await call(api.$provideEditSessionIdentityMatch(second, current, baseline, token));
      if (!await check(first) || !await check(second)) return;
      if (match === Match.Complete) message('The edit session identities match.', 'info');
      else if (match === Match.Partial) message('The edit session identities partially match.', 'info');
      else if (match === Match.None) message('The edit session identities do not match.', 'info');
      else message('The extension could not compare the edit session identities.');
    } catch {
      message('The workspace identity request failed.');
    } finally {
      if (pending === job) pending = undefined;
      job.source.dispose();
    }
  }

  return {
    commands, run, cancel,
    service: {
      $registerCanonicalUriProvider: (handle, scheme) => register(canonical, handle, scheme),
      $unregisterCanonicalUriProvider: handle => unregister(canonical, handle),
      $registerEditSessionIdentityProvider: (handle, scheme) => register(sessions, handle, scheme),
      $unregisterEditSessionIdentityProvider: handle => unregister(sessions, handle),
    },
  };
}

import { CancellationError } from 'vs/base/common/errors.js';
import { URI } from 'vs/base/common/uri.js';
import { say } from './words.mjs';

const text = value => typeof value === 'string' ? value : undefined;

/** `publisher.name@1.2.3`, or `@prerelease` for the newest one of these. */
function split(target) {
  const [, id, version] = /^([^.]+\..+)@(prerelease|\d+\.\d+\.\d+(?:-.*)?)$/.exec(target) ?? [undefined, target];
  return version === 'prerelease' ? { id, previews: true } : { id, version };
}

/** A reason is a text, or an object that also names what comes next. */
function why(value) {
  if (typeof value === 'string') return value;
  return [text(value?.reason), text(value?.action)].filter(Boolean).join(' · ') || undefined;
}

/**
 * Commands with which an extension installs, removes or shows another one.
 * The window asks the user first. An installation starts this process again,
 * so nobody hears about a success.
 */
export function createExtensionRequests(request) {
  async function ask(message) {
    const { ok, value } = await request({ type: 'extensionRequest', ...message });
    if (!ok) throw value ? new Error(value) : new CancellationError();
  }
  const show = (op, id, tab, feature) => ask({ op, id: text(id), tab: text(tab), feature: text(feature) });
  return new Map([
    ['workbench.extensions.installExtension', (target, options) => {
      const common = { op: 'install', enable: options?.enable === true, reason: why(options?.justification) };
      if (typeof target === 'string') {
        const { id, version, previews } = split(target);
        return ask({ ...common, id, version, previews: previews ?? options?.installPreReleaseVersion === true });
      }
      const uri = URI.revive(target);
      if (uri?.scheme !== 'file') throw new Error('Expected the ID of an extension or the URI of a VSIX file.');
      return ask({ ...common, file: uri.fsPath });
    }],
    ['workbench.extensions.uninstallExtension', id => {
      if (!id) throw new Error(say('Extension id required.'));
      return ask({ op: 'uninstall', id: text(id) });
    }],
    ['extension.open', (id, tab, preserveFocus, feature) => show('open', id, tab, feature)],
    ['_extensions.manage', (id, tab, preserveFocus, feature) => show('manage', id, tab, feature)],
  ]);
}

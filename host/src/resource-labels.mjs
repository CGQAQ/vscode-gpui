import { homedir } from 'node:os';
import { sep } from 'node:path';
import { dirname, extUri } from 'vs/base/common/resources.js';
import { Disposable } from 'vs/base/common/lifecycle.js';
import { URI } from 'vs/base/common/uri.js';
import { MainThreadLabelService } from 'vs/workbench/api/browser/mainThreadLabelService.js';
import { LabelService } from 'vs/workbench/services/label/common/labelService.js';

// Apply the same defaults as the workbench contribution handler. Keep
// malformed extension data out of both the renderer and the profile cache.
function formatter(value) {
  if (typeof value?.scheme !== 'string' || !value.scheme ||
      (value.authority != null && typeof value.authority !== 'string') ||
      (value.home != null && typeof value.home !== 'string') ||
      !value.formatting || typeof value.formatting !== 'object') return;
  const formatting = { ...value.formatting };
  if (typeof formatting.label !== 'string') formatting.label = '${authority}${path}';
  if (typeof formatting.separator !== 'string') formatting.separator = sep;
  return { ...value, formatting };
}

const text = value => typeof value === 'string' ? value : undefined;

export function createResourceLabels({ extensions, storage, log }) {
  // The pinned service owns authority globs, home and path substitutions,
  // platform separators, precedence, and the bounded runtime formatter cache.
  const profile = {
    getObject(key, scope, fallback) {
      try {
        const raw = storage.$initializeExtensionStorage(true, 'workbench/' + key);
        const list = raw && JSON.parse(raw)?.formatters;
        if (Array.isArray(list)) return { formatters: list.map(formatter).filter(Boolean) };
      } catch (error) { log(error.message); }
      return fallback;
    },
    store(key, value) {
      try { storage.$setValue(true, 'workbench/' + key, value); }
      catch (error) { log(error.message); }
    },
    remove(key) { this.store(key, {}); },
  };
  const home = URI.file(homedir());
  const labels = new LabelService(undefined, undefined, { defaultUriScheme: 'file', userHome: () => home },
    { getEnvironment: async () => null }, profile, undefined, { extUri });
  for (const extension of extensions) {
    const contributed = extension.contributes?.resourceLabelFormatters;
    if (!Array.isArray(contributed)) continue;
    for (const candidate of contributed) {
      const entry = formatter(candidate);
      if (!entry) continue;
      if (!extension.enabledApiProposals?.includes('contribLabelFormatterWorkspaceTooltip')) delete entry.formatting.workspaceTooltip;
      labels.registerFormatter(entry);
    }
  }
  return {
    service: new MainThreadLabelService(undefined, {
      registerCachedFormatter(value) {
        const entry = formatter(value);
        return entry ? labels.registerCachedFormatter(entry) : Disposable.None;
      },
    }),
    onDidChange: labels.onDidChangeFormatters,
    /** What the status bar and the title of a window call another computer. */
    place: authority => labels.getHostLabel('vscode-remote', authority),
    /** The same for the folder of an extension. Without a rule for it, that is the place in its address. */
    host: uri => labels.getHostLabel(uri.scheme, uri.authority),
    hostTip: uri => text(labels.getHostTooltip(uri.scheme, uri.authority)),
    /** What VS Code adds to the name of a workspace there, such as "SSH: box". */
    suffix: uri => text(labels.findFormatting(uri)?.workspaceSuffix),
    /** The rule for paths in the folder of an extension, if there is one. The window follows it. */
    style(uri) {
      const rule = labels.findFormatting(uri);
      if (!rule) return;
      const skipped = rule.stripPathSegments;
      return {
        label: rule.label, separator: rule.separator, prefix: text(rule.authorityPrefix), suffix: text(rule.workspaceSuffix),
        bare: !!rule.stripPathStartingSeparator, skipped: Number.isSafeInteger(skipped) && skipped > 0 ? skipped : 0,
        drive: !!rule.normalizeDriveLetter, home: !!rule.tildify,
      };
    },
    format(uri) {
      if (!labels.findFormatting(uri) && !labels.getUriHome(uri)) return;
      return {
        title: labels.getUriBasenameLabel(uri),
        resourceLabel: labels.getUriLabel(uri),
        description: labels.getUriLabel(dirname(uri)),
      };
    },
  };
}

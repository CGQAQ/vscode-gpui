// The upstream extension host owns the public Clipboard, Dialog and Progress
// APIs. Keep OS interaction on the native side of the workbench pipe.
import { isAbsolute } from 'node:path';
import { providerDialog } from './provider-dialog.mjs';
import { say } from './words.mjs';
import { URI } from 'vs/base/common/uri.js';
import { mnemonicButtonLabel } from 'vs/base/common/labels.js';

// Code - OSS extension progress IDs grow upwards. Native operations share
// the same progress list and cancellation channel, so allocate downwards
// from a single counter across tools, profile transfers and downloads.
let nextProgressId = Number.MAX_SAFE_INTEGER;
export const localProgressId = () => nextProgressId--;

function local(path) {
  return typeof path === 'string' && isAbsolute(path) && !path.includes('\0');
}

function fileFilters(filters = {}) {
  return Object.fromEntries(Object.entries(filters).map(([name, extensions]) => {
    if (!Array.isArray(extensions)) throw new Error('Invalid file dialog filters');
    return [name, extensions.map(extension => {
      if (typeof extension !== 'string' || !extension || /[\/\\\0]/.test(extension)) {
        throw new Error('Invalid file dialog filter extension');
      }
      const suffix = extension.replace(/^\*?\./, '');
      if (!suffix || (suffix !== '*' && suffix.includes('*'))) {
        throw new Error('Invalid file dialog filter extension');
      }
      return suffix;
    })];
  }));
}

const progressPlace = location => location === undefined || location === 10 ? 'window'
  : location === 15 ? 'notification' : 'view';
// Containers with numbers of their own. All others come with their name.
const progressViews = { 1: 'workbench.view.explorer', 3: 'workbench.view.scm', 5: 'workbench.view.extensions' };

export function createNativeUI({ ext, request, send, open, files }) {
  // Serialize modal prompts, including consent for every clipboard operation.
  // MainThreadClipboard does not carry the calling extension's identity.
  let pending = Promise.resolve();
  function prompt(event, token) {
    const result = pending.then(() => request(event, token));
    // Retain only settlement, never keep the last clipboard value in this queue.
    pending = result.then(() => {}, () => {});
    return result;
  }

  async function modalMessage(level, text, detail, commands = [], token) {
    // Only handles cross the pipe. The upstream ExtHostMessageService maps
    // the answer back to the original string or MessageItem, even for duplicates.
    const buttons = commands.filter(item => typeof item.title === 'string').map(item => {
      const labels = mnemonicButtonLabel(item.title);
      return {
        handle: item.handle, isCloseAffordance: !!item.isCloseAffordance,
        label: process.platform === 'win32' ? labels.withMnemonic : labels.withoutMnemonic,
      };
    });
    const reply = await prompt({ type: 'modalMessage', level, text: typeof text === 'string' ? text : '',
      detail: typeof detail === 'string' ? detail : undefined, buttons }, token);
    if (!reply.ok) return buttons.findLast(button => button.isCloseAffordance)?.handle;
    return buttons.find(button => button.handle === reply.value)?.handle;
  }

  async function dialog(operation, options = {}) {
    const save = operation === 'save';
    const directories = !save && !!options.canSelectFolders;
    const label = save ? options.saveLabel : options.openLabel;
    const filters = fileFilters(options.filters);
    const all = Object.values(filters).flat().map(type => type.toLowerCase());
    // The first ending goes to names without one.
    const types = all.includes('*') ? [] : all;
    const start = options.defaultUri ? URI.revive(options.defaultUri) : undefined;
    const event = {
      type: 'fileDialog', operation,
      files: !directories || !!options.canSelectFiles, directories,
      multiple: !save && !!options.canSelectMany,
      defaultPath: start?.scheme === 'file' && local(start.fsPath) ? start.fsPath : undefined,
      title: typeof options.title === 'string' ? options.title : undefined,
      label: typeof label === 'string' ? label : undefined,
      filters: Object.entries(filters), types,
    };
    if (start && start.scheme !== 'file') {
      const chosen = await providerDialog({
        files: files(), open, tell: text => send({ type: 'message', level: 'info', text }),
        confirm: async text => await modalMessage('warn', text, undefined, [{ handle: 0, title: say('Yes') }]) === 0,
      }, { start, save, wantFiles: event.files, wantFolders: directories, many: event.multiple, title: event.title,
        label: event.label, types });
      return save ? chosen?.[0] : chosen;
    }
    const { ok, value } = await prompt(event);
    if (!ok) return;
    // A save dialog only selects a destination. Never change or write it.
    if (save) return local(value) ? URI.file(value) : undefined;
    if (!Array.isArray(value) || !value.length || (!event.multiple && value.length > 1) || !value.every(local)) return;
    return value.map(path => URI.file(path));
  }

  function writeClipboard(text, token) {
    return prompt({ type: 'clipboard', operation: 'write', text }, token);
  }

  const active = new Map();
  const publish = state => send({ type: 'progress', ...state });
  return {
    modalMessage, writeClipboard,
    async copyShare(text, link, token) {
      const { ok } = await writeClipboard(text, token);
      if (!ok || token.isCancellationRequested) return false;
      const buttons = link ? [{ handle: 0, title: say('Open Link') }] : [];
      return await modalMessage('info', link ? say('Copied link to clipboard!') : say('Copied text to clipboard!'),
        text, buttons, token) === 0;
    },
    async readForPaste(plain) {
      const { ok, value, copyId } = await prompt({ type: 'clipboard', operation: plain ? 'read' : 'paste' });
      if (!ok) return;
      if (typeof value === 'string') return { text: value, copyId };
      if (!plain && value?.error) send({ type: 'message', level: 'warn', text: value.error });
      if (!plain && value?.image) return { image: value.image };
      if (!plain && Array.isArray(value?.paths)) return { paths: value.paths };
    },
    saveAsPrompt: target => prompt({ type: 'saveAsRequest', target }),
    services: {
      MainThreadClipboard: {
        async $readText() {
          const { ok, value } = await prompt({ type: 'clipboard', operation: 'read' });
          if (!ok || typeof value !== 'string') throw new Error('Clipboard read was not approved');
          return value;
        },
        async $writeText(text) {
          if (typeof text !== 'string') throw new Error('Clipboard text must be a string');
          const { ok } = await writeClipboard(text);
          if (!ok) throw new Error('Clipboard write was not approved');
        },
      },
      MainThreadDialogs: {
        $showOpenDialog: options => dialog('open', options),
        $showSaveDialog: options => dialog('save', options),
      },
      MainThreadProgress: {
        $startProgress(id, { title, source, cancellable, location }, extension) {
          const label = typeof source === 'string' ? source : source?.label;
          const state = {
            id, title: String(title || label || extension || 'Extension'),
            message: '', cancellable: !!cancellable, done: false, place: progressPlace(location),
            view: typeof location === 'string' ? location : progressViews[location],
          };
          if (source?.id) state.source = { id: source.id, label };
          active.set(id, state);
          publish(state);
        },
        $progressReport(id, { message, increment }) {
          const state = active.get(id);
          if (!state) return; // A throttled report can arrive after completion.
          if (typeof message === 'string') state.message = message;
          if (Number.isFinite(increment)) {
            state.percent = Math.max(0, Math.min(100, (state.percent ?? 0) + increment));
          }
          publish(state);
        },
        $progressEnd(id) {
          const state = active.get(id);
          if (!state) return;
          active.delete(id);
          publish({ ...state, done: true, cancellable: false });
        },
      },
    },
    events: {
      cancelProgress({ id }) {
        const state = active.get(id);
        if (!state?.cancellable) return;
        state.cancellable = false;
        publish(state);
        return ext.ExtHostProgress.$acceptProgressCanceled(id);
      },
    },
  };
}

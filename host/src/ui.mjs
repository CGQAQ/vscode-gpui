import { createAppLinks } from './app-links.mjs';
import { createQuickInput } from './quick-input.mjs';
import { createOutput } from './output.mjs';
import { createNativeUI } from './ui-native.mjs';
import { createPanels } from './panels.mjs';
import { statusBar } from './status-bar.mjs';
import { keyOf } from './texts.mjs';
import { unsupportedSchemas } from 'vs/platform/markers/common/markerService.js';
import { Emitter } from 'vs/base/common/event.js';
import { URI } from 'vs/base/common/uri.js';

const place = range => ({
  line: range.startLineNumber - 1, character: range.startColumn - 1,
  endLine: range.endLineNumber - 1, endCharacter: range.endColumn - 1,
});

// A code can be a link to its explanation. Only local files can be opened
// from the related places, the others still show what they say.
const code = value => value ? (typeof value === 'object'
  ? { value: String(value.value), target: value.target && URI.revive(value.target).toString(true) } : { value: String(value) }) : undefined;
function related({ resource, message, ...range }) {
  const uri = URI.revive(resource);
  const local = uri.scheme === 'file' || uri.scheme === 'untitled';
  return { path: local ? keyOf(uri) : uri.path, local, message, ...place(range) };
}

// VS Code drops the mistakes in its editor playground. Ours shows them in the
// text, and leaves them out of the list of problems.
const isPractice = uri => uri.scheme === 'walkThroughSnippet' && uri.path.startsWith('/playground/');

function diagnostics(send, ext) {
  // Extensions and tasks can share an owner. The markers of tasks are in `own`, too.
  const byOwner = new Map(), own = new WeakSet(), changed = new Emitter();
  function publish(uris) {
    const items = [];
    for (const [owner, files] of byOwner) for (const [path, { markers }] of files) {
      for (const marker of markers) items.push({
        path, owner, ...place(marker), message: marker.message, source: marker.source, code: code(marker.code),
        modelVersionId: marker.modelVersionId, tags: marker.tags, related: marker.relatedInformation?.map(related),
        severity: { 8: 'error', 4: 'warn', 2: 'info', 1: 'hint' }[marker.severity] ?? 'info',
      });
    }
    send({ type: 'diagnostics', items });
    changed.fire(uris);
  }
  const service = {
    $changeMany(owner, entries) {
      const files = byOwner.get(owner) ?? new Map(), uris = [], lost = [];
      for (const [given, markers] of entries) {
        const uri = URI.revive(given);
        if (unsupportedSchemas.has(uri.scheme) && !isPractice(uri)) continue;
        const key = keyOf(uri);
        uris.push(uri);
        if (files.get(key)?.markers.some(marker => own.has(marker))) lost.push(uri);
        if (markers?.length) files.set(key, { uri, markers });
        else files.delete(key);
      }
      byOwner.set(owner, files);
      publish(uris);
      if (lost.length) tell(lost);
    },
    $clear(owner) {
      const uris = [...byOwner.get(owner)?.values() ?? []].map(file => file.uri);
      byOwner.delete(owner);
      publish(uris);
    },
  };
  // What the editor finds itself. Extensions only hear of this, they know the rest.
  function tell(uris) {
    void ext.ExtHostDiagnostics.$acceptMarkersChange(uris.map(uri => {
      const key = keyOf(uri);
      return [uri, [...byOwner.values()].flatMap(files => files.get(key)?.markers ?? []).filter(marker => own.has(marker))];
    }));
  }
  return { service, own: {
    onDidChange: changed.event,
    $changeMany(owner, entries) {
      for (const [, markers] of entries) for (const marker of markers) own.add(marker);
      service.$changeMany(owner, entries);
      tell(entries.map(([uri]) => uri));
    },
    /** The markers of an owner, or of a file. */
    read: (owner, uri) => [...byOwner].flatMap(([name, files]) => owner !== undefined && name !== owner ? []
      : [...uri ? [files.get(keyOf(uri))].filter(Boolean) : files.values()].flatMap(file => file.markers.map(marker => ({ ...marker, owner: name, resource: file.uri })))),
  } };
}

export function createUI({ ext, request, send, flushOutput, log, logLevel, workspace, extensions, execute, dispatch, activate, provided, isApart, files, outputFile, storage }) {
  const quick = createQuickInput({ ext, send, folders: () => workspace?.folders });
  const output = createOutput({ ext, send, flushOutput, log, base: logLevel });
  const problems = diagnostics(send, ext);
  const native = createNativeUI({ ext, request, send, open: quick.open, files });
  const panels = createPanels({ ext, send, workspace, storage, log, files, outputFile, provided, isApart });
  const status = statusBar({ ext, extensions, log, send, execute, dispatch });
  const links = createAppLinks({ ext, request, send, activate, extensions });
  const state = {
    isFocused: process.env.CODE_GPUI_WINDOW_FOCUSED !== '0',
    isActive: process.env.CODE_GPUI_WINDOW_ACTIVE !== '0',
  };
  delete process.env.CODE_GPUI_WINDOW_FOCUSED;
  delete process.env.CODE_GPUI_WINDOW_ACTIVE;
  function windowState({ focused, active }) {
    if (typeof focused === 'boolean' && state.isFocused !== focused) {
      state.isFocused = focused;
      ext.ExtHostWindow.$onDidChangeWindowFocus(focused);
    }
    if (typeof active === 'boolean' && state.isActive !== active) {
      state.isActive = active;
      ext.ExtHostWindow.$onDidChangeWindowActive(active);
    }
  }
  // A link that the user clicked in a file or a page opens a site or a mail.
  // Whoever trusts the folder trusts it, too. An extension can also start any
  // other program that the system knows for a link.
  async function openExternal(resource, original, clicked) {
    const scheme = resource.scheme.toLowerCase();
    if (scheme === 'code-gpui') return links.open(resource);
    const web = scheme === 'https' || scheme === 'http';
    if (web ? !resource.authority : clicked && scheme !== 'mailto') return false;
    const uri = URI.revive(resource);
    const url = original || (web || clicked ? uri.toString() : encodeURI(uri.toString(true)));
    const target = URL.parse(url);
    if (target?.protocol !== scheme + ':' || web && (target.username || target.password)) return false;
    return (await request({ type: 'openExternal', url, clicked })).ok;
  }
  return {
    start: status.start, tips: { status: status.tip, pick: quick.tip },
    panels, openExternal, problems: problems.own, choose: quick.choose, open: quick.open, listsReady: quick.ready, modalMessage: native.modalMessage, writeClipboard: native.writeClipboard,
    copyShare: native.copyShare, saveAsPrompt: native.saveAsPrompt, readForPaste: native.readForPaste,
    events: { ...quick.events, ...panels.events, ...native.events, ...output.events, statusClick: status.click, windowState },
    showView: panels.showView,
    isViewFocused: panels.isViewFocused, windowFocused: () => state.isFocused,
    services: {
      ...panels.services, ...native.services,
      MainThreadWindow: {
        $getInitialState: () => ({ ...state }),
        $openUri: (resource, original) => openExternal(resource, original),
      },
      MainThreadUrls: links.service,
      MainThreadQuickOpen: quick.service,
      MainThreadDiagnostics: problems.service,
      MainThreadMessageService: {
        async $showMessage(severity, text, options, commands) {
          const level = ['info', 'info', 'warn', 'error'][severity] || 'info';
          // VS Code shows nothing without a text, and nobody closes that.
          if (!options?.modal && (typeof text !== 'string' || !text)) return new Promise(() => {});
          if (options?.modal) return native.modalMessage(level, text, options.detail, commands);
          const sender = options?.source;
          const source = sender && { id: sender.identifier.value, label: sender.label };
          // Both settle when somebody closes the message, not earlier.
          if (!commands?.length) return void await request({ type: 'message', level, text, source });
          const items = commands.map(({ handle, title }) => ({ handle, label: title }));
          // The window shows it as a message with buttons, not as a list.
          const reply = await request({ type: 'pick', title: text, items, notice: { level, source } });
          return reply.ok ? reply.value : undefined;
        },
      },
      MainThreadStatusBar: status.service,
      ...output.services,
    },
  };
}

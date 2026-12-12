import { createPanels } from './panels.mjs';
import { filePath } from './documents.mjs';
import { URI } from 'vs/base/common/uri.js';

function quickOpen({ request, ext, send }) {
  const waiting = new Map();
  return {
    // VS Code may start a picker before the extension's item promise resolves.
    async $show(instance, options, token) {
      const items = await new Promise(resolve => {
        waiting.set(instance, resolve);
        token.onCancellationRequested(() => resolve(undefined));
      });
      waiting.delete(instance);
      if (!items || token.isCancellationRequested) return;
      const { ok, value } = await request({
        type: 'pick', title: options.title, placeholder: options.placeHolder || options.prompt,
        items: items.filter(item => item.type !== 'separator').map(({ handle, label, description }) =>
          ({ handle, label, description })),
      }, token);
      if (ok && typeof value === 'number') return options.canPickMany ? [value] : value;
    },
    $setItems(instance, items) { waiting.get(instance)?.(items); },
    $setError(instance) { waiting.get(instance)?.(undefined); },
    async $input(options = {}, validate, token) {
      // Never collect passwords in a visible text field.
      if (options.password) throw new Error('Password input is not supported');
      const { ok, value } = await request({
        type: 'pick', title: options.title ?? options.prompt, placeholder: options.placeHolder,
      }, token);
      if (!ok || typeof value !== 'string') return;
      if (validate) {
        const result = await ext.ExtHostQuickOpen.$validateInput(value);
        if (result && (typeof result === 'string' || result.severity === 3)) {
          send({ type: 'message', level: 'error', text: result.content ?? result });
          return;
        }
      }
      return value;
    },
  };
}

function diagnostics(send) {
  const byOwner = new Map();
  function publish() {
    const items = [];
    for (const files of byOwner.values()) for (const [path, markers] of files) {
      for (const marker of markers) items.push({
        path, line: marker.startLineNumber - 1, character: marker.startColumn - 1,
        endLine: marker.endLineNumber - 1, endCharacter: marker.endColumn - 1,
        message: marker.message, source: marker.source,
        severity: { 8: 'error', 4: 'warn', 2: 'info', 1: 'hint' }[marker.severity] ?? 'info',
      });
    }
    send({ type: 'diagnostics', items });
  }
  return {
    $changeMany(owner, entries) {
      const files = byOwner.get(owner) ?? new Map();
      for (const [uri, markers] of entries) {
        if (uri.scheme !== 'file') continue;
        if (markers?.length) files.set(filePath(uri), markers);
        else files.delete(filePath(uri));
      }
      byOwner.set(owner, files);
      publish();
    },
    $clear(owner) { byOwner.delete(owner); publish(); },
  };
}

export function createUI({ ext, request, send, log, workspace }) {
  const channels = new Map();
  const panels = createPanels({ ext, send, workspace });
  const handlers = new Map();
  async function openExternal(resource, original) {
    if (resource.scheme !== 'https' || !resource.authority) return false;
    const url = original || URI.revive(resource).toString();
    const target = URL.parse(url);
    if (target?.protocol !== 'https:' || target.username || target.password) return false;
    return (await request({ type: 'openExternal', url })).ok;
  }
  return {
    panels, openExternal,
    events: panels.events,
    showView: panels.showView,
    isViewFocused: panels.isViewFocused,
    services: {
      ...panels.services,
      MainThreadWindow: {
        $getInitialState: () => ({ isFocused: true, isActive: true }),
        $asExternalUri: uri => uri,
        $openUri: openExternal,
      },
      MainThreadUrls: {
        $registerUriHandler(handle, extensionId) { handlers.set(handle, extensionId.value.toLowerCase()); },
        $unregisterUriHandler(handle) { handlers.delete(handle); },
        $createAppUri(uri) {
          if (![...handlers.values()].includes(uri.authority?.toLowerCase())) throw new Error('No URI handler registered');
          return uri;
        },
      },
      MainThreadQuickOpen: quickOpen({ request, ext, send }),
      MainThreadDiagnostics: diagnostics(send),
      MainThreadMessageService: {
        async $showMessage(severity, text, options, commands) {
          if (commands?.length) {
            const items = commands.map(({ handle, title }) => ({ handle, label: title }));
            const reply = await request({ type: 'pick', title: text, placeholder: options.detail, items });
            return reply.ok ? reply.value : undefined;
          }
          send({ type: 'message', level: ['info', 'info', 'warn', 'error'][severity] || 'info', text });
        },
      },
      MainThreadStatusBar: {
        $setEntry(id, _statusId, _extension, _name, text, tooltip, _provider, command) {
          send({ type: 'status', id: String(id), text, command: command?.id, tooltip: tooltip?.value ?? tooltip });
        },
        $disposeEntry: id => send({ type: 'status', id: String(id), text: '' }),
      },
      MainThreadOutputService: {
        $register(label, resource) {
          channels.set(resource.path, label);
          return resource.path;
        },
        $dispose(id) { channels.delete(id); },
        $reveal: id => ext.ExtHostOutputService.$setVisibleChannel(id),
        $close: () => ext.ExtHostOutputService.$setVisibleChannel(null),
        $update() {},
      },
      MainThreadLogger: {
        $createLogger(resource, options) {
          if (options?.extensionId && options.name) channels.set(resource.path, options.name);
        },
        $registerLogger() {}, $deregisterLogger(resource) { channels.delete(resource.path); }, $flush() {}, $setVisibility() {},
        $log(resource, entries) {
          const channel = channels.get(resource.path);
          for (const [level, text] of entries) {
            if (channel) send({ type: 'output', text: '[' + channel + '] ' + text });
            else if (level >= 4) log(text);
          }
        },
      },
    },
  };
}

import { createNativeUI } from './ui-native.mjs';
import { createPanels } from './panels.mjs';
import { codicon } from './extensions.mjs';
import { filePath } from './documents.mjs';
import { URI } from 'vs/base/common/uri.js';
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { hash } from 'vs/base/common/hash.js';
import { ThemeIcon } from 'vs/base/common/themables.js';

export function statusLabel(text, name) {
  const plain = stripIcons(text);
  if (plain === text) return { text };
  // Keep the single leading glyph for SCM commands and plain-label consumers.
  const leading = /^\s*\$\(([A-Za-z0-9-]+)(?:~[A-Za-z]+)?\)/.exec(text);
  const icon = leading ? codicon('$(' + leading[1] + ')') : undefined;
  return { ...icon, text: plain.trim() || (icon ? '' : name) };
}

// Mirror renderLabelWithIcons without importing the browser DOM renderer.
const iconPattern = new RegExp('(\\\\)?\\$\\(' + ThemeIcon.iconNameExpression +
  '(?:' + ThemeIcon.iconModifierExpression + ')?\\)', 'g');
function statusParts(text, fallback) {
  const parts = [];
  let start = 0;
  let literal = '';
  for (const match of text.matchAll(iconPattern)) {
    literal += text.slice(start, match.index);
    start = match.index + match[0].length;
    if (match[1]) {
      literal += match[0].slice(1);
      continue;
    }
    const icon = codicon(match[0]);
    if (icon) {
      if (literal) parts.push({ text: literal });
      parts.push(icon);
      literal = '';
    }
  }
  literal += text.slice(start);
  if (!parts.length && !literal.trim() && fallback) literal = fallback;
  if (literal) parts.push({ text: literal });
  return parts;
}

function statusBar({ send, execute, dispatch }) {
  const entries = new Map();
  let nextRevision = 0;
  return {
    click({ id, revision }) {
      const entry = entries.get(id);
      if (!entry || revision !== entry.revision || !entry.command?.id) return;
      dispatch(execute(entry.command.id, entry.command.arguments ?? []));
    },
    service: {
      $setEntry(entryId, statusId, extension, name, text, tooltip, _provider, command,
        color, backgroundColor, alignLeft, priority) {
        const id = String(entryId);
        const placement = entries.get(id)?.placement ?? {
          left: alignLeft, priority: priority ?? 0, secondary: hash(extension ?? statusId),
        };
        const revision = ++nextRevision;
        // Commands with arguments can refer to private objects cached by
        // ExtHostCommands. Keep their delegate and arguments in this process.
        entries.set(id, { placement, revision, command: text ? command : undefined });
        const label = statusLabel(text, name);
        send({ type: 'status', id, ...label, parts: statusParts(text, label.text),
          ...placement, revision, command: command?.id, tooltip: tooltip?.value ?? tooltip,
          color: typeof color === 'string' ? color : color && { id: color.id },
          background: backgroundColor?.id });
      },
      $disposeEntry(entryId) {
        const id = String(entryId);
        entries.delete(id);
        send({ type: 'status', id, text: '' });
      },
    },
  };
}

function quickOpen({ request, ext, send }) {
  const waiting = new Map();
  return {
    // VS Code may start a picker before the extension's item promise resolves.
    async $show(instance, options, token) {
      let cancellation;
      const items = await new Promise(resolve => {
        waiting.set(instance, resolve);
        cancellation = token.onCancellationRequested(() => resolve(undefined));
      });
      cancellation.dispose();
      waiting.delete(instance);
      if (!items || token.isCancellationRequested) return;
      const many = options.canPickMany === true;
      const choices = items.filter(item => item.type !== 'separator').map(({ handle, label, description, picked }) =>
        ({ handle, label, description, picked: many && picked === true ? true : undefined }));
      const { ok, value } = await request({
        type: 'pick', title: options.title, placeholder: options.placeHolder || options.prompt,
        items: choices, canPickMany: many || undefined,
      }, token);
      if (!ok) return;
      if (!many) return choices.find(item => item.handle === value)?.handle;
      if (!Array.isArray(value)) return;
      // Handles index the original array, which can have gaps for separators.
      const handles = new Set(value);
      return choices.filter(item => handles.has(item.handle)).map(item => item.handle);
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

export function createUI({ ext, request, send, log, workspace, execute, dispatch }) {
  const channels = new Map();
  const native = createNativeUI({ ext, request, send });
  const panels = createPanels({ ext, send, workspace });
  const status = statusBar({ send, execute, dispatch });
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
    events: { ...panels.events, ...native.events, statusClick: status.click },
    showView: panels.showView,
    isViewFocused: panels.isViewFocused,
    services: {
      ...panels.services, ...native.services,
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
      MainThreadStatusBar: status.service,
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

import { createAppLinks } from './app-links.mjs';
import { asExternalUri } from './uri-openers.mjs';
import { createQuickInput } from './quick-input.mjs';
import { createOutput } from './output.mjs';
import { createNativeUI } from './ui-native.mjs';
import { createPanels } from './panels.mjs';
import { codicon } from './extensions.mjs';
import { keyOf } from './texts.mjs';
import { unsupportedSchemas } from 'vs/platform/markers/common/markerService.js';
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
export function statusParts(text, fallback) {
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
        color, backgroundColor, alignLeft, priority, accessibilityInformation) {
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
          spoken: accessibilityInformation?.label,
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

function diagnostics(send) {
  const byOwner = new Map();
  function publish() {
    const items = [];
    for (const [owner, files] of byOwner) for (const [path, markers] of files) {
      for (const marker of markers) items.push({
        path, owner, ...place(marker), message: marker.message, source: marker.source, code: code(marker.code),
        modelVersionId: marker.modelVersionId, tags: marker.tags, related: marker.relatedInformation?.map(related),
        severity: { 8: 'error', 4: 'warn', 2: 'info', 1: 'hint' }[marker.severity] ?? 'info',
      });
    }
    send({ type: 'diagnostics', items });
  }
  return {
    $changeMany(owner, entries) {
      const files = byOwner.get(owner) ?? new Map();
      for (const [uri, markers] of entries) {
        if (unsupportedSchemas.has(uri.scheme) && !isPractice(uri)) continue;
        const key = keyOf(URI.revive(uri));
        if (markers?.length) files.set(key, markers);
        else files.delete(key);
      }
      byOwner.set(owner, files);
      publish();
    },
    $clear(owner) { byOwner.delete(owner); publish(); },
  };
}

export function createUI({ ext, request, send, flushOutput, log, logLevel, workspace, extensions, execute, dispatch, activate, provided, isApart }) {
  const quick = createQuickInput({ ext, request, send });
  const output = createOutput({ ext, send, flushOutput, log, base: logLevel });
  const native = createNativeUI({ ext, request, send });
  const panels = createPanels({ ext, send, workspace, extensions, provided, isApart });
  const status = statusBar({ send, execute, dispatch });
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
  // A link that the user clicked in a file or a page may be of more kinds than
  // one that an extension opens. Whoever trusts the folder trusts it, too.
  async function openExternal(resource, original, clicked) {
    if (resource.scheme === 'code-gpui') return links.open(resource);
    const schemes = clicked ? ['https', 'http', 'mailto'] : ['https', 'http'];
    if (!schemes.includes(resource.scheme) || !(resource.authority || resource.scheme === 'mailto')) return false;
    const url = original || URI.revive(resource).toString();
    const target = URL.parse(url);
    if (target?.protocol !== resource.scheme + ':' || target.username || target.password) return false;
    return (await request({ type: 'openExternal', url, clicked })).ok;
  }
  return {
    panels, openExternal, choose: quick.choose, modalMessage: native.modalMessage, writeClipboard: native.writeClipboard,
    copyShare: native.copyShare, saveAsPrompt: native.saveAsPrompt, readForPaste: native.readForPaste,
    events: { ...quick.events, ...panels.events, ...native.events, ...output.events, statusClick: status.click, windowState },
    showView: panels.showView,
    isViewFocused: panels.isViewFocused, windowFocused: () => state.isFocused,
    services: {
      ...panels.services, ...native.services,
      MainThreadWindow: {
        $getInitialState: () => ({ ...state }),
        $asExternalUri: asExternalUri,
        $openUri: (resource, original) => openExternal(resource, original),
      },
      MainThreadUrls: links.service,
      MainThreadQuickOpen: quick.service,
      MainThreadDiagnostics: diagnostics(send),
      MainThreadMessageService: {
        async $showMessage(severity, text, options, commands) {
          const level = ['info', 'info', 'warn', 'error'][severity] || 'info';
          if (options?.modal) return native.modalMessage(level, text, options.detail, commands);
          const sender = options?.source;
          const source = sender && { id: sender.identifier.value, label: sender.label };
          if (commands?.length) {
            const items = commands.map(({ handle, title }) => ({ handle, label: title }));
            // The window shows it as a message with buttons, not as a list.
            const reply = await request({ type: 'pick', title: text, items, notice: { level, source } });
            return reply.ok ? reply.value : undefined;
          }
          send({ type: 'message', level, text, source });
        },
      },
      MainThreadStatusBar: status.service,
      ...output.services,
    },
  };
}

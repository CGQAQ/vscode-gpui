import { targetColumn } from './tabs.mjs';
import { randomUUID } from 'node:crypto';
import { VSBuffer } from 'vs/base/common/buffer.js';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { extUri } from 'vs/base/common/resources.js';
import { ThemeIcon } from 'vs/base/common/themables.js';
import { URI } from 'vs/base/common/uri.js';
import { SerializableObjectWithBuffers } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';
import { filePath } from './documents.mjs';
import { codicon } from './extensions.mjs';
import { iconPicture } from './item-icons.mjs';
import { isLocalResource, isProvidedResource, providedResource } from './webview-uri.mjs';
import { createViewStates } from './webview-states.mjs';
import { allFolders } from './workspace.mjs';

// Code - OSS replaces typed arrays with references to a shared buffer list.
// Keep the references intact and encode only the binary sections for JSON.
function withinBudget(buffers, length) {
  return Array.isArray(buffers) && buffers.length <= 1024 &&
    buffers.reduce((n, buffer) => n + length(buffer), 0) <= 32 * 1024 * 1024;
}

// Code - OSS converts ViewColumn to zero-based positions before the RPC.
export function placement({ viewColumn, preserveFocus } = {}) {
  const column = targetColumn(viewColumn);
  if (column !== undefined || preserveFocus) return { column, preserveFocus: !!preserveFocus };
}

const port = value => Number.isInteger(value) && value > 0 && value < 65536;

export function createPanels({ ext, send, workspace, storage, log, files, outputFile = () => {}, provided = () => {}, isApart = () => false }) {
  const panels = new Map();
  const states = createViewStates({ storage, log });
  const providers = new Map();
  const serializers = new Map();
  const waiting = new Map();
  const requested = new Set();
  let focused;

  function setIcon(id, value) {
    const panel = panels.get(id);
    if (!panel || panel.viewId) return;
    const look = ThemeIcon.isThemeIcon(value) ? codicon('$(' + value.id + ')') : { picture: iconPicture(value)?.picture };
    const event = { type: 'panelIcon', id, ...look };
    if (panel.published) send(event);
    else panel.pendingIcon = event;
  }

  // A provider may set all three header fields before supplying its HTML.
  // Publish the initial snapshot after the native view exists. Later changes
  // must leave the loaded page, focus and message channel alone.
  function metadata(id, changes) {
    const panel = panels.get(id);
    if (!panel?.viewId) return;
    Object.assign(panel, changes);
    panel.pendingMetadata = !panel.published;
    if (panel.published) {
      const { title, description = null, badge = null } = panel;
      send({ type: 'viewMetadata', id, title, description, badge });
    }
  }

  function update(id, changes, reveal = false) {
    const panel = panels.get(id);
    if (!panel) return;
    Object.assign(panel, changes);
    if (!reveal && panel.html === undefined) return;
    const { title, html = '', options, viewId } = panel;
    const scripts = options.enableScripts === true;
    const roots = options.localResourceRoots || [];
    send({
      type: 'panel', id, title, viewId, viewType: panel.viewType, secondary: panel.secondary, custom: panel.custom,
      serializer: serializers.get(panel.viewType) === panel.owner ? panel.owner : undefined,
      restoredFrom: panel.restoredFrom,
      ...panel.placement,
      html, storage: panel.storage, enableScripts: scripts, enableForms: options.enableForms ?? scripts,
      roots: roots.filter(isLocalResource).map(filePath),
      folders: roots.filter(isProvidedResource).map(root => URI.revive(root).toString()),
      ports: (options.portMapping ?? []).map(({ webviewPort, extensionHostPort }) => [webviewPort, extensionHostPort])
        .filter(pair => pair.every(port)),
      find: panel.find || undefined, state: viewId && !panel.published ? states.get(viewId) : undefined,
    });
    panel.placement = undefined;
    panel.published = true;
    if (panel.pendingMetadata) metadata(id, {});
    if (panel.pendingIcon) {
      send(panel.pendingIcon);
      panel.pendingIcon = undefined;
    }
  }

  function create(id, panel, provider) {
    // Pages of one kind share what they store, as those with the same origin
    // do in Code - OSS.
    const owner = panel.owner ?? provider?.toLowerCase();
    if (owner) panel.storage = JSON.stringify([owner, panel.viewId ?? panel.viewType]);
    panels.set(id, panel);
    // An immediate assignment to webview.html can populate the first frame.
    // From another extension host it takes a moment.
    if (provider && isApart(provider)) setTimeout(publish, 100, id);
    else setImmediate(publish, id);
  }

  function publish(id) {
    const panel = panels.get(id);
    if (panel && !panel.published) update(id, {}, true);
  }

  // Restoration must not block the stdin queue. A serializer can await a
  // workbench prompt, or wait for its page to send a ready message.
  async function restore(draft, activate, dispatch) {
    if (requested.has(draft.id)) return;
    requested.add(draft.id);
    await activate('onWebviewPanel:' + draft.viewType);
    const attempt = () => {
      if (serializers.get(draft.viewType) !== draft.owner) return;
      waiting.delete(draft.id);
      dispatch(deserialize(draft));
    };
    waiting.set(draft.id, attempt);
    attempt();
  }

  function register(viewType, owner) {
    if (owner) serializers.set(viewType, owner);
    else serializers.delete(viewType);
    // Registration can follow creation or be disposed while a panel is open.
    for (const [id, panel] of panels) {
      if (panel.owner && panel.viewType === viewType && panel.published) update(id, {}, true);
    }
    if (owner) for (const attempt of waiting.values()) attempt();
  }

  function restored(id, panel) {
    if (panel.restoredFrom) {
      send({ type: 'webviewRestored', id, from: panel.restoredFrom, disposed: !panels.has(id) || undefined });
      panel.restoredFrom = undefined;
    }
  }

  async function deserialize({ id: from, viewType, owner, title, state, column, active, find }) {
    const id = randomUUID();
    // Never recover markup, file access or script privileges from disk.
    // The current serializer supplies its own webview.options and HTML.
    const panel = { owner, viewType, title, restoredFrom: from, options: {}, find: find === true,
      placement: { column, background: !active } };
    panels.set(id, panel);
    try {
      await ext.ExtHostWebviewPanels.$deserializeWebviewPanel(id, viewType, {
        title, owner, state, active, webviewOptions: {}, panelOptions: { enableFindWidget: find === true },
      }, column + 1);
      if (panels.get(id) !== panel) return;
      if (!panel.published) update(id, {}, true);
      restored(id, panel);
    } catch (error) {
      // Leave the last known-good snapshot available for the next host.
      panel.restoredFrom = undefined;
      await dispose(id, true);
      throw error;
    }
  }

  // An editor of another kind can take the place of this one.
  async function dispose(id, fromExtension, replaced) {
    const panel = panels.get(id);
    if (!panel) return;
    panels.delete(id);
    panel.willDispose?.();
    restored(id, panel);
    if (fromExtension) send({ type: 'dispose', id, replaced });
    if (panel.viewId) await ext.ExtHostWebviewViews.$disposeWebviewView(id);
    else await ext.ExtHostWebviewPanels.$onDidDisposeWebviewPanel(id);
    await panel.dispose?.();
  }

  async function panelFocus({ id, sidebar = id, secondary = id, below = id, editors = [id], columns = {} }) {
    focused = id;
    const states = {};
    for (const [handle, panel] of panels) {
      if (panel.viewId) {
        // A manifest only specifies the initial place. The handles refer to
        // live webview views, including instances relocated by the user.
        const visible = [sidebar, secondary, below].flat().includes(handle);
        await ext.ExtHostWebviewViews.$onDidChangeWebviewViewVisibility(handle, visible);
      } else {
        const active = handle === id;
        const selected = editors.indexOf(handle);
        const position = columns[handle] ?? Math.max(0, selected);
        states[handle] = { visible: active || selected >= 0, active, position };
      }
    }
    if (Object.keys(states).length) await ext.ExtHostWebviewPanels.$onDidChangeWebviewPanelViewStates(states);
  }

  function reveal(id, showOptions) {
    const panel = panels.get(id);
    if (!panel) return;
    // WebviewView.show takes a boolean, unlike WebviewPanel.reveal's options.
    const viewOptions = panel.viewId && typeof showOptions === 'boolean' ? { preserveFocus: showOptions } : undefined;
    if (panel.published) {
      send({ type: 'reveal', id, ...(panel.viewId ? viewOptions : placement(showOptions)) });
    } else if (viewOptions) {
      panel.placement = viewOptions;
    } else if (showOptions && !panel.viewId) {
      // reveal() may arrive between createWebviewPanel and the first HTML.
      // Fold it into the initial publication so native never opens a second tab.
      panel.placement = placement({
        viewColumn: showOptions.viewColumn ?? panel.placement?.column,
        preserveFocus: showOptions.preserveFocus,
      });
    }
  }

  // Pages can't read other file systems, so the window asks for each file.
  // The page of an output in a notebook has the token of the output.
  async function file({ id, output, request, url }) {
    let data;
    try {
      const uri = providedResource(url);
      if (uri && output) data = await outputFile(output, uri.with({ query: '' }));
      const roots = panels.get(id)?.options.localResourceRoots ?? [];
      if (uri && roots.some(root => extUri.isEqualOrParent(uri.with({ query: '' }), URI.revive(root)))) {
        const { buffer } = await files().$readFile(uri);
        data = Buffer.from(buffer.buffer, buffer.byteOffset, buffer.byteLength).toString('base64');
      }
    } catch { /* The page hears that there is no such file. */ }
    send({ type: 'webviewFile', request, data });
  }

  async function showView({ viewId, title, secondary }) {
    for (const [id, panel] of panels) if (panel.viewId === viewId) return reveal(id);
    const provider = providers.get(viewId);
    if (!provider) throw new Error('No provider registered for ' + viewId);
    const id = randomUUID();
    create(id, {
      viewId, title, defaultTitle: title, secondary,
      options: { localResourceRoots: [...allFolders(workspace).map(folder => folder.uri), provider.location] },
    }, provider.id.value);
    try {
      await ext.ExtHostWebviewViews.$resolveWebviewView(id, viewId, title, states.value(viewId), CancellationToken.None);
    } catch (error) {
      await dispose(id, true);
      throw error;
    }
  }

  return {
    showView, create, publish, dispose, reveal, shutdown: states.store,
    /** A page may name any address. Only links that a click may follow are returned. */
    link(id, href) {
      const { options } = panels.get(id) ?? {};
      if (!options || typeof href !== 'string') return;
      const uri = URI.parse(href);
      const commands = options.enableCommandUris;
      const allowed = uri.scheme === 'command'
        ? commands === true || (Array.isArray(commands) && commands.includes(uri.path))
        : ['http', 'https', 'mailto', 'code-gpui'].includes(uri.scheme);
      return allowed ? uri : undefined;
    },
    /** The id that conditions of menus know as `webviewId`. */
    viewType(id) {
      const panel = panels.get(id);
      return panel?.viewId ?? panel?.viewType;
    },
    restore, focused: () => focused, registered: viewId => providers.has(viewId),
    isViewFocused: () => !!panels.get(focused)?.viewId,
    activeEditor() {
      const panel = panels.get(focused);
      if (panel && !panel.viewId) return { id: focused, viewType: panel.viewType, path: panel.custom?.path };
    },
    events: {
      panelFocus,
      dispose: ({ id }) => dispose(id, false),
      webviewFile: event => void file(event),
      webviewState({ id, state }) {
        const { viewId } = panels.get(id) ?? {};
        if (viewId) states.set(viewId, state ?? undefined);
      },
      webviewMessage({ id, message, buffers = [] }) {
        if (!panels.has(id) || !withinBudget(buffers, value => typeof value === 'string' ? value.length : Infinity)) return;
        const decoded = buffers.map(value => VSBuffer.wrap(Buffer.from(value, 'base64')));
        return ext.ExtHostWebviews.$onMessage(id, JSON.stringify(message), new SerializableObjectWithBuffers(decoded));
      },
    },
    services: {
      MainThreadWebviewPanels: {
        $createWebviewPanel(extension, id, viewType, { title, webviewOptions, panelOptions }, showOptions) {
          create(id, { owner: extension.id.value.toLowerCase(), title, viewType, options: webviewOptions,
            find: panelOptions?.enableFindWidget === true, placement: placement(showOptions) });
        },
        $disposeWebview(id) {
          // A binary provider owns its model. Keep it available until the
          // native save/discard prompt completes.
          if (panels.get(id)?.dirty?.()) send({ type: 'closeCustom', id });
          else return dispose(id, true);
        },
        $setTitle: (id, title) => update(id, { title }),
        $setIconPath: setIcon,
        $reveal: reveal,
        $registerSerializer(viewType, { owner }) { register(viewType, owner); },
        $unregisterSerializer(viewType) { register(viewType); },
      },
      MainThreadWebviewViews: {
        $registerWebviewViewProvider(extension, viewId) { providers.set(viewId, extension); provided(viewId); },
        $unregisterWebviewViewProvider(viewId) { providers.delete(viewId); },
        $setWebviewViewTitle(id, title) {
          metadata(id, { title: typeof title === 'string' ? title : panels.get(id)?.defaultTitle });
        },
        $setWebviewViewDescription(id, description) {
          metadata(id, { description: typeof description === 'string' ? description : null });
        },
        $setWebviewViewBadge(id, badge) {
          const { value, tooltip } = badge ?? {};
          metadata(id, { badge: Number.isSafeInteger(value) && value >= 0
            ? { value, tooltip: typeof tooltip === 'string' ? tooltip : '' } : null });
        },
        $show: reveal,
      },
      MainThreadWebviews: {
        $setHtml: (id, html) => update(id, { html }),
        $setOptions: (id, options) => update(id, { options }),
        $postMessage(id, json, ...buffers) {
          if (!panels.get(id)?.published || !withinBudget(buffers, b => 4 * Math.ceil(b.byteLength / 3))) return false;
          const encoded = buffers.length ? buffers.map(b => Buffer.from(b.buffer).toString('base64')) : undefined;
          send({ type: 'postMessage', id, message: JSON.parse(json), buffers: encoded });
          return true;
        },
      },
    },
  };
}

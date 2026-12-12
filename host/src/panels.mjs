import { randomUUID } from 'node:crypto';
import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { SerializableObjectWithBuffers } from 'vs/workbench/services/extensions/common/proxyIdentifier.js';
import { filePath } from './documents.mjs';

export function createPanels({ ext, send, workspace }) {
  const panels = new Map();
  const providers = new Map();
  let focused;
  function update(id, changes, reveal = false) {
    const panel = panels.get(id);
    if (!panel) return;
    Object.assign(panel, changes);
    if (!reveal && panel.html === undefined) return;
    const { title, html = '', options, viewId } = panel;
    send({
      type: 'panel', id, title, viewId, custom: panel.custom, html, enableScripts: options.enableScripts === true,
      roots: (options.localResourceRoots || []).filter(uri => uri.scheme === 'file' && !uri.authority).map(filePath),
    });
  }

  function create(id, panel) {
    panels.set(id, panel);
    // An immediate assignment to webview.html can populate the first frame.
    setImmediate(() => { if (panels.get(id)?.html === undefined) update(id, {}, true); });
  }

  async function dispose(id, fromExtension) {
    const panel = panels.get(id);
    if (!panel) return;
    panels.delete(id);
    if (fromExtension) send({ type: 'dispose', id });
    if (panel.viewId) await ext.ExtHostWebviewViews.$disposeWebviewView(id);
    else await ext.ExtHostWebviewPanels.$onDidDisposeWebviewPanel(id);
    await panel.dispose?.();
  }

  async function panelFocus({ id, sidebar = id }) {
    focused = id;
    const states = {};
    for (const [handle, panel] of panels) {
      const visible = handle === (panel.viewId ? sidebar : id);
      if (panel.viewId) {
        await ext.ExtHostWebviewViews.$onDidChangeWebviewViewVisibility(handle, visible);
      } else {
        states[handle] = { visible, active: visible, position: 0 };
      }
    }
    if (Object.keys(states).length) await ext.ExtHostWebviewPanels.$onDidChangeWebviewPanelViewStates(states);
  }

  function reveal(id) {
    if (panels.has(id)) send({ type: 'reveal', id });
  }

  async function showView({ viewId, title }) {
    for (const [id, panel] of panels) if (panel.viewId === viewId) return reveal(id);
    const provider = providers.get(viewId);
    if (!provider) throw new Error('No provider registered for ' + viewId);
    const id = randomUUID();
    create(id, {
      viewId, title, defaultTitle: title,
      options: { localResourceRoots: [URI.file(workspace), provider.location] },
    });
    try {
      await ext.ExtHostWebviewViews.$resolveWebviewView(id, viewId, title, undefined, CancellationToken.None);
    } catch (error) {
      await dispose(id, true);
      throw error;
    }
  }

  return {
    showView, create, dispose, reveal, focused: () => focused,
    isViewFocused: () => !!panels.get(focused)?.viewId,
    events: {
      panelFocus,
      dispose: ({ id }) => dispose(id, false),
      webviewMessage: ({ id, message }) => panels.has(id) &&
        ext.ExtHostWebviews.$onMessage(id, JSON.stringify(message), new SerializableObjectWithBuffers([])),
    },
    services: {
      MainThreadWebviewPanels: {
        $createWebviewPanel(_extension, id, _viewType, { title, webviewOptions }) {
          create(id, { title, options: webviewOptions });
        },
        $disposeWebview(id) {
          // A binary provider owns its model. Keep it available until the
          // native save/discard prompt completes.
          if (panels.get(id)?.dirty?.()) send({ type: 'closeCustom', id });
          else return dispose(id, true);
        },
        $setTitle: (id, title) => update(id, { title }),
        $reveal: reveal,
        // The host owns serializer callbacks. There is no cross-session restore yet.
        $registerSerializer() {}, $unregisterSerializer() {},
      },
      MainThreadWebviewViews: {
        $registerWebviewViewProvider(extension, viewId) { providers.set(viewId, extension); },
        $unregisterWebviewViewProvider(viewId) { providers.delete(viewId); },
        $setWebviewViewTitle(id, value) { update(id, { title: value ?? panels.get(id)?.defaultTitle }); },
        $show: reveal,
      },
      MainThreadWebviews: {
        $setHtml: (id, html) => update(id, { html }),
        $setOptions: (id, options) => update(id, { options }),
        $postMessage(id, json, ...buffers) {
          if (!panels.has(id) || buffers.length) return false;
          send({ type: 'postMessage', id, message: JSON.parse(json) });
          return true;
        },
      },
    },
  };
}

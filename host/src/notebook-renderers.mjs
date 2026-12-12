// A notebook selects data, never the code or resource root for its preview.
// Only contributed modules from the loaded extension registry can render it.
import { randomUUID } from 'node:crypto';
import { realpathSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { parse } from 'vs/base/common/glob.js';
import { URI } from 'vs/base/common/uri.js';
import { isWithin } from './workspace.mjs';
import { asWebviewUri } from './webview-uri.mjs';

const maxPanels = 8;
const maxBytes = 1024 * 1024;

function registry(extensions) {
  const renderers = new Map();
  for (const extension of extensions) {
    const entries = extension.contributes?.notebookRenderer;
    if (!Array.isArray(entries)) continue;
    for (const entry of entries) {
      const { id, entrypoint, mimeTypes, requiresMessaging } = entry ?? {};
      // Renderer inheritance and kernel preloads need a shared browser context.
      if (typeof id !== 'string' || !id || renderers.has(id) || typeof entrypoint !== 'string'
        || !Array.isArray(mimeTypes) || entry.dependencies?.length) continue;
      const messaging = ['always', 'optional'].includes(requiresMessaging)
        && !!(extension.main || extension.browser);
      if (requiresMessaging === 'always' && !messaging) continue;
      try {
        const root = realpathSync(extension.extensionLocation.fsPath);
        const path = realpathSync(resolve(root, entrypoint));
        if (!isWithin(root, path) || !statSync(path).isFile()) continue;
        const src = asWebviewUri(URI.file(path)).toString();
        const patterns = mimeTypes.filter(m => typeof m === 'string' && m.length)
          .map(m => parse(m, { ignoreCase: true }));
        renderers.set(id, { id, root, src, messaging, matches: mime => patterns.some(match => match(mime)) });
      } catch {
        // A broken contribution must not prevent the serializer from loading.
      }
    }
  }
  return [...renderers.values()];
}

export function createRenderers({ extensions, ext, books, notify, activate }) {
  const renderers = registry(extensions);

  function clear(book, handle) {
    for (const [token, slot] of book.renderers) {
      if (slot.handle === handle) book.renderers.delete(token);
    }
  }

  function select(book, handle, output, budget) {
    if (!renderers.length || book.renderers.size >= maxPanels) return;
    for (const { mime, valueBytes } of output.items) {
      if (valueBytes.byteLength > Math.min(maxBytes, budget.bytes)) continue;
      const renderer = renderers.find(r => r.matches(mime));
      if (!renderer) continue;
      const metadata = output.metadata ?? {};
      const size = valueBytes.byteLength + Buffer.byteLength(JSON.stringify(metadata));
      if (size > Math.min(maxBytes, budget.bytes)) continue;
      budget.bytes -= size;
      const token = randomUUID();
      const { id, root, src, messaging } = renderer;
      book.renderers.set(token, { id, handle, messaging, ready: false });
      return {
        mime, data: Buffer.from(valueBytes.buffer).toString('base64'),
        renderer: { id, token, root, src, messaging, output: output.outputId ?? token, metadata },
      };
    }
  }

  async function receive(book, { op, token, message }) {
    const slot = book.renderers.get(token);
    if (!slot) return;
    if (op === 'rendererFailed') return book.renderers.delete(token);
    if (!slot.messaging) return;
    if (op === 'rendererReady') {
      slot.ready = true;
      await activate('onRenderer:' + slot.id);
    } else if (slot.ready) {
      await activate('onRenderer:' + slot.id);
      if (!book.closed && book.renderers.has(token)) {
        await ext.ExtHostNotebookRenderers.$postRendererMessage(book.id, slot.id, message);
      }
    }
  }

  const service = {
    $postMessage(editorId, rendererId, message) {
      let sent = false;
      for (const book of books.values()) {
        if (book.closed || (editorId != null && book.id !== editorId)) continue;
        for (const [token, slot] of book.renderers) {
          if (slot.ready && slot.id === rendererId) {
            notify(book, 'rendererMessage', { token, message });
            sent = true;
          }
        }
      }
      return sent;
    },
  };
  return { select, clear, receive, service };
}

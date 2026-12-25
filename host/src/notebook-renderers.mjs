// Notebook data selects a MIME type, never a module path or a resource root.
import { randomUUID } from 'node:crypto';
import { realpathSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { URI } from 'vs/base/common/uri.js';
import { NotebookOutputRendererInfo } from 'vs/workbench/contrib/notebook/common/notebookOutputRenderer.js';
import { NotebookRendererMatch, RENDERER_EQUIVALENT_EXTENSIONS } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';
import { isWithin } from './workspace.mjs';
import { asWebviewUri, isLocalResource } from './webview-uri.mjs';

const builtin = 'vscode.builtin-renderer';
// The workbench only keeps a few pages alive, those near what is on screen.
const maxPages = 500;
const maxBytes = 8 * 1024 * 1024;
const strings = values => Array.isArray(values) && values.every(v => typeof v === 'string' && v.length);

function localModule(extension, file) {
  if (!extension || typeof file !== 'string' || !file) return;
  try {
    const root = realpathSync(extension.extensionLocation.fsPath);
    const candidate = resolve(root, file);
    if (!isWithin(root, candidate) || !isLocalResource(URI.file(candidate))) return;
    const path = realpathSync(candidate);
    const uri = URI.file(path);
    if (isLocalResource(uri) && isWithin(root, path) && statSync(path).isFile()) {
      return { root, src: asWebviewUri(uri).toString() };
    }
  } catch {
    // Missing files or broken symlinks must not disable unrelated renderers.
  }
}

function registry(extensions) {
  const renderers = new Map();
  const preloads = [];
  const owners = new Map();
  for (const extension of extensions) {
    const { notebookRenderer, notebookPreload, notebooks } = extension.contributes ?? {};
    if (Array.isArray(notebooks)) for (const entry of notebooks) owners.set(entry?.type, extension.identifier.value);
    if (Array.isArray(notebookPreload)) {
      for (const entry of notebookPreload) {
        const script = localModule(extension, entry?.entrypoint);
        if (script) preloads.push({ type: entry.type, script });
      }
    }
    if (!Array.isArray(notebookRenderer)) continue;
    for (const entry of notebookRenderer) {
      const { id, entrypoint, mimeTypes = [], requiresMessaging } = entry ?? {};
      const parent = entrypoint?.extends;
      if (typeof id !== 'string' || !id || renderers.has(id) ||
        (typeof entrypoint !== 'string' && (typeof parent !== 'string' || !parent)) ||
        !strings(mimeTypes) || !strings(entry.dependencies ?? []) || !strings(entry.optionalDependencies ?? [])) continue;
      const messaging = ['always', 'optional'].includes(requiresMessaging)
        && !!(extension.main || extension.browser);
      if (requiresMessaging === 'always' && !messaging) continue;
      const script = localModule(extension, parent ? entrypoint.path : entrypoint);
      if (!script) continue;
      const info = new NotebookOutputRendererInfo({ ...entry, mimeTypes, extension });
      renderers.set(id, { info, module: { id, parent, messaging, dependencies: entry.dependencies ?? [], ...script } });
    }
  }
  return { renderers, preloads, owners };
}

// Only selected controllers can contribute kernel scripts. Resolve them
// against their registered extension, never a caller-supplied directory.
function kernelScripts(extensions, kernel) {
  const result = [];
  const extension = extensions.find(e => e.identifier.value === kernel?.extensionId.value);
  for (const { uri, provides } of kernel?.preloads ?? []) {
    const resource = URI.revive(uri);
    if (!resource || !isLocalResource(resource) || !strings(provides)) continue;
    const script = localModule(extension, resource.fsPath);
    if (script) result.push({ ...script, provides });
  }
  return result;
}

export function createRenderers({ extensions, ext, books, notify, activate, kernels }) {
  const { renderers, preloads, owners } = registry(extensions);
  const preferred = new Map();
  const environments = new WeakMap();

  function environment(book) {
    const kernel = kernels.get(book.kernel);
    const previous = environments.get(book);
    if (previous && previous.kernel === kernel) return previous;
    const scripts = kernelScripts(extensions, kernel);
    const provides = scripts.flatMap(script => script.provides);
    const eligible = new Map([...renderers].filter(([, { info }]) =>
      !info.hardDependencies.defined || info.hardDependencies.matches(provides)));
    // A missing parent, an unsatisfied dependency anywhere in the chain or
    // a cycle makes the entire branch unavailable, even via getRenderer().
    for (const [id, { module }] of eligible) {
      const seen = new Set([id]);
      let parent = module.parent;
      while (parent) {
        if (seen.has(parent) || !eligible.has(parent)) {
          eligible.delete(id);
          break;
        }
        seen.add(parent);
        parent = eligible.get(parent).module.parent;
      }
    }
    const modules = [...eligible.values()].map(r => r.module);
    const staticScripts = preloads.filter(p => p.type === book.viewType).map(p => p.script);
    const result = { eligible, modules, kernel, provides, scripts: [...staticScripts, ...scripts] };
    environments.set(book, result);
    return result;
  }

  function clear(book, handle) {
    for (const [token, slot] of book.renderers) {
      if (slot.handle === handle) book.renderers.delete(token);
    }
  }

  const key = (book, mime) => book.viewType + '\n' + mime;

  /** The renderers for a kind of output, best first. One without an id stands
   * for the workbench, which takes the place of the built-in renderer. */
  function matching(book, mime, drawn) {
    const { eligible, provides } = environment(book);
    const choice = preferred.get(key(book, mime));
    const owner = owners.get(book.viewType);
    const found = [];
    const add = (id, score, owns, way) => {
      const order = id === choice ? 1 : owns ? 2 : id === builtin ? 4 : 3;
      found.push({ mime, ...way, score: order * 256 + score });
    };
    for (const [id, { info }] of eligible) {
      const score = info.matches(mime, provides);
      if (score === NotebookRendererMatch.Never || (id === builtin && drawn)) continue;
      const extension = info.extensionId.value;
      const owns = extension === owner || !!RENDERER_EQUIVALENT_EXTENSIONS.get(extension)?.has(book.viewType);
      add(id, score, owns, { id, name: `${info.displayName || id} (${extension})` });
    }
    if (drawn) add(builtin, NotebookRendererMatch.Pure, false, {});
    return found.sort((a, b) => a.score - b.score);
  }

  /** Give an output to a renderer, if it is not too large. */
  function attach(book, handle, output, { mime, valueBytes }, id, budget) {
    if (book.renderers.size >= maxPages) return;
    const { eligible, modules, scripts } = environment(book);
    const metadata = output.metadata ?? {};
    const size = valueBytes.byteLength + Buffer.byteLength(JSON.stringify(metadata));
    if (size > Math.min(maxBytes, budget.bytes)) return;
    budget.bytes -= size;
    const token = randomUUID();
    book.renderers.set(token, { handle, eligible, pages: new Map(), kernel: book.kernel, scripts: !!scripts.length });
    return {
      mime, data: Buffer.from(valueBytes.buffer).toString('base64'),
      renderer: { id, token, modules, preloads: scripts, output: output.outputId ?? token, metadata },
    };
  }

  // Each editor has a page of its own for an output. One that shows a single
  // output stands for the editor in front.
  async function receive(book, { op, token, view, rendererId, message }) {
    const slot = book.renderers.get(token);
    if (!slot || book.closed) return;
    const page = slot.pages.get(view) ?? new Set();
    const editor = () => (book.editors.get(view) ?? book.front).id;
    if (op === 'rendererFailed') {
      slot.pages.delete(view);
      return book.editors.size < 2 && book.renderers.delete(token);
    }
    if (op === 'kernelMessage') {
      if (slot.scripts && slot.kernel === book.kernel && kernels.has(slot.kernel)) {
        return ext.ExtHostNotebookKernels.$acceptKernelMessageFromRenderer(slot.kernel, editor(), message);
      }
      return;
    }
    if (!slot.eligible.get(rendererId)?.module.messaging) return;
    if (op === 'rendererDisabled') return page.delete(rendererId);
    if (op === 'rendererReady') {
      slot.pages.set(view, page.add(rendererId));
      await activate('onRenderer:' + rendererId);
    } else if (page.has(rendererId)) {
      await activate('onRenderer:' + rendererId);
      if (!book.closed && book.renderers.has(token) && page.has(rendererId)) {
        await ext.ExtHostNotebookRenderers.$postRendererMessage(editor(), rendererId, message);
      }
    }
  }

  /** Send a message to the pages of one editor, or of all without an id. */
  function send(editorId, rendererId, message, pagesOf) {
    let sent = false;
    for (const book of books.values()) {
      if (book.closed || (editorId != null && !book.editors.has(editorId))) continue;
      for (const [token, slot] of book.renderers) {
        for (const view of pagesOf(slot, book)) {
          notify(book, 'rendererMessage', { token, view, rendererId, message });
          sent = true;
        }
      }
    }
    return sent;
  }

  const service = {
    $postMessage(editorId, rendererId, message) {
      return send(editorId, rendererId, message, ({ pages }, book) => [...pages.keys()].filter(view =>
        pages.get(view).has(rendererId) && (editorId == null || (book.editors.get(view) ?? book.front).id === editorId)));
    },
  };
  function postKernelMessage(handle, editorId, message) {
    // Without a name, the message goes to all pages.
    return kernels.has(handle) && send(editorId, undefined, message, (slot, { editors }) =>
      slot.scripts && slot.kernel === handle ? [editors.size > 1 ? editorId ?? undefined : undefined] : []);
  }
  return { matching, attach, clear, receive, service, postKernelMessage,
    prefer: (book, { mime, id }) => preferred.set(key(book, mime), id ?? builtin) };
}

import { URI } from 'vs/base/common/uri.js';
import { CancellationTokenSource } from 'vs/base/common/cancellation.js';
import { isLocalResource } from './webview-uri.mjs';
import { resourceOf } from './texts.mjs';

// One inset belongs to one *visible editor*, not to all panes of its file.
// The upstream API disposes it on an editor change. Native cancellation also
// covers a tab going away while its creation message is still in the pipe.
export function createEditorInsets({ docs, ext, workspace, extensions, request, send }) {
  const api = ext.ExtHostEditorInsets;
  const insets = new Map();
  const owners = new Map();
  function add(list) {
    for (const e of list) owners.set(e.identifier.value.toLowerCase(), e.extensionLocation);
  }
  add(extensions);

  function options(entry, value) {
    const requested = value?.localResourceRoots;
    const roots = requested === undefined
      ? [...workspace.folders.map(f => f.uri), entry.location]
      : Array.isArray(requested) ? requested.map(root => URI.revive(root)) : [];
    return {
      enableScripts: value?.enableScripts === true,
      roots: [...new Set(roots.filter(uri => uri && isLocalResource(uri)).map(uri => uri.fsPath))],
    };
  }

  // Comparisons expose a TextEditor for their modified side. Its ID stays
  // stable on refresh, but the immutable comparison and its rows do not.
  function current(entry) {
    if (!entry.comparison) return true;
    const doc = docs.editorDocument(entry.editor);
    return !!doc && docs.visibleEditors().has(entry.editor)
      && docs.diffTab(entry.editor) === entry.comparison
      && doc.model === entry.model && doc.version === entry.version;
  }

  function publish(entry) {
    if (!current(entry)) return;
    const { handle, generation, tabId, path, uri, line, height, html, policy } = entry;
    send({ type: 'editorInset', op: 'open', handle, generation, tabId, path, uri, line, height, html,
      diffVersion: entry.comparison?.diffVersion, ...policy });
    entry.published = true;
  }

  function remove(handle) {
    const entry = insets.get(handle);
    if (!entry) return;
    insets.delete(handle);
    entry.cancel.dispose(true);
    return entry;
  }

  const service = {
    $createEditorInset(handle, editor, resource, afterLine, height, value, owner, location) {
      if (insets.has(handle)) return;
      const doc = docs.visibleEditors().has(editor) && docs.editorDocument(editor);
      const tabId = docs.editorTabId(editor);
      const expected = doc && (doc.uri ?? resourceOf(doc.path));
      const root = owners.get(owner.value.toLowerCase());
      const comparison = docs.diffTab(editor);
      if (!expected || !tabId || expected.toString() !== URI.revive(resource)?.toString()
          || (comparison && (comparison.diffVersion == null
            || comparison.uri.toString() !== expected.toString()
            || (comparison.snapshot && comparison.snapshot.text !== doc.text)))
          || !root || root.toString() !== URI.revive(location)?.toString()
          || !Number.isSafeInteger(afterLine) || afterLine < 1 || !Number.isSafeInteger(height)
          || height < 1 || height > 4096 || insets.size >= 128) {
        return api.$onDidDispose(handle);
      }
      const entry = {
        handle, editor, tabId, location: root, line: afterLine - 1, height,
        ...(comparison ? { comparison, model: doc.model, version: doc.version, uri: comparison.modified }
          : doc.uri ? { uri: expected.toString() } : { path: doc.path }),
        generation: 1, cancel: new CancellationTokenSource(), html: '',
      };
      entry.policy = options(entry, value);
      insets.set(handle, entry);
      // A synchronous html assignment should populate the initial page.
      setImmediate(() => { if (insets.get(handle) === entry && !entry.published) publish(entry); });
    },
    $setHtml(handle, html) {
      const entry = insets.get(handle);
      if (!entry || typeof html !== 'string' || (entry.published && html === entry.html)) return;
      entry.html = html;
      publish(entry);
    },
    $setOptions(handle, value) {
      const entry = insets.get(handle);
      if (!entry) return;
      const next = options(entry, value);
      if (JSON.stringify(next) === JSON.stringify(entry.policy)) return;
      entry.policy = next;
      if (entry.published) {
        // Rebuild the browser on policy changes. Drop any in-flight messages
        // and ignore late callbacks from the browser with the old permissions.
        entry.cancel.dispose(true);
        entry.cancel = new CancellationTokenSource();
        entry.generation++;
        publish(entry);
      }
    },
    async $postMessage(handle, message) {
      const entry = insets.get(handle);
      if (!entry?.policy.enableScripts || !current(entry)) return false;
      if (!entry.published) publish(entry);
      const { generation, cancel } = entry;
      const result = await request({ type: 'editorInset', op: 'post', handle, generation, message }, cancel.token);
      return result.ok && result.value === true && insets.get(handle)?.generation === generation && current(entry);
    },
    $disposeEditorInset(handle) {
      if (remove(handle)?.published) send({ type: 'editorInset', op: 'dispose', handle });
    },
  };
  return {
    add, service,
    sync() {
      for (const entry of insets.values()) {
        if (current(entry)) continue;
        service.$disposeEditorInset(entry.handle);
        api.$onDidDispose(entry.handle);
      }
    },
    event({ handle, generation, event, message }) {
      const entry = insets.get(handle);
      if (!entry?.published || entry.generation !== generation) return;
      if (event === 'dispose') {
        remove(handle);
        return api.$onDidDispose(handle);
      }
      if (event === 'message' && entry.policy.enableScripts && current(entry)) return api.$onDidReceiveMessage(handle, message);
    },
    shutdown() { for (const handle of insets.keys()) remove(handle); },
  };
}

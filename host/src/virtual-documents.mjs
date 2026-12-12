import { URI } from 'vs/base/common/uri.js';
import { FileChangeType } from 'vs/platform/files/common/files.js';
import { posix } from 'node:path';
import { targetColumn } from './tabs.mjs';
import { decodeText } from './text-encoding.mjs';
import { detectMode } from './modes.mjs';

// Native provider tabs have separate IDs and never enter the local-file map,
// even when a URI's path is identical to an open file's absolute path.
function validate(text) {
  if (typeof text !== 'string') throw new Error('No content for virtual document');
  if (Buffer.byteLength(text) > 16 * 1024 * 1024) throw new Error('Virtual document exceeds 16 MiB');
  if (!text.isWellFormed() || text.includes('\0')) throw new Error('Expected a text document');
  return text;
}

export function createVirtualDocuments({ ext, activate, change, send, request }) {
  const providers = new Map();
  const fileSystems = new Map();
  const documents = new Map();
  let onChange;
  const lookup = (map, scheme) => [...map].find(([, value]) => value === scheme)?.[0];
  const providerInfo = (scheme, capabilities) =>
    ext.ExtHostFileSystemInfo.$acceptProviderInfos({ scheme }, capabilities);

  async function read(uri, bytes = false) {
    if (lookup(providers, uri.scheme) === undefined && lookup(fileSystems, uri.scheme) === undefined) {
      await activate('onFileSystem:' + uri.scheme);
    }
    const handle = lookup(providers, uri.scheme);
    if (handle !== undefined) return ext.ExtHostDocumentContentProviders.$provideTextDocumentContent(handle, uri);
    const fs = lookup(fileSystems, uri.scheme);
    if (fs !== undefined) {
      const value = await ext.ExtHostFileSystem.$readFile(fs, uri);
      if (bytes) return value.buffer;
      if (value.byteLength > 16 * 1024 * 1024) throw new Error('Virtual document exceeds 16 MiB');
      return decodeText(value.buffer).text;
    }
  }

  async function open(resource) {
    const uri = URI.revive(resource);
    if (documents.has(uri.toString())) return uri;
    return adopt(uri, await read(uri));
  }

  async function adopt(uri, text, diff = false) {
    validate(text);
    if (!documents.has(uri.toString())) {
      const languageId = detectMode(uri.path, text) || 'plaintext';
      documents.set(uri.toString(), { uri, text, languageId, version: 1, managed: diff, pending: 0, revision: 0 });
      await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta({ addedDocuments: [{
        uri, versionId: 1, lines: text.split(/\r\n|\r|\n/), EOL: text.includes('\r\n') ? '\r\n' : '\n',
        languageId, isDirty: false, encoding: 'utf8',
      }] });
    } else if (diff) await update(uri, text);
    return uri;
  }

  async function update(resource, text) {
    const uri = URI.revive(resource);
    const doc = documents.get(uri.toString());
    if (!doc) return;
    const revision = ++doc.revision;
    text ??= await read(uri);
    if (documents.get(uri.toString()) !== doc || doc.revision !== revision || text === doc.text) return;
    validate(text);
    const delta = change(doc.text, text);
    doc.text = text;
    await ext.ExtHostDocuments.$acceptModelChanged(uri, {
      versionId: ++doc.version, changes: [delta], eol: text.includes('\r\n') ? '\r\n' : '\n',
    }, false);
    if (doc.displayed || doc.pending) send(snapshot(doc));
    onChange?.(uri);
  }

  function snapshot(doc) {
    const { uri, text, version, languageId } = doc;
    return {
      type: 'virtualDocument', uri: uri.toString(), title: posix.basename(uri.path) || uri.authority || uri.scheme,
      languageId, version, text,
    };
  }

  async function show(resource, options, label) {
    const [column, opts] = Array.isArray(options) ? options : [options?.position, options];
    const uri = await open(resource);
    const key = uri.toString();
    const doc = documents.get(key);
    if (!doc) throw new Error('Document closed while opening');
    doc.pending++;
    try {
      const event = snapshot(doc);
      if (typeof label === 'string' && label.trim()) event.title = label;
      const range = opts?.selection;
      if (range) {
        event.anchor = { line: range.startLineNumber - 1, character: range.startColumn - 1 };
        event.activePosition = { line: range.endLineNumber - 1, character: range.endColumn - 1 };
      }
      const reply = await request({
        ...event, column: targetColumn(column), preserveFocus: !!opts?.preserveFocus,
        preview: typeof opts?.pinned === 'boolean' ? !opts.pinned : undefined,
      });
      if (!reply.ok) throw new Error('Could not open virtual editor');
      return 'virtual:' + key;
    } finally {
      doc.pending--;
      if (doc.managed && !doc.pending && !doc.retained) await release(key, doc);
    }
  }

  async function release(key, doc) {
    if (documents.get(key) !== doc) return;
    documents.delete(key);
    await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta({ removedDocuments: [doc.uri] });
  }

  return {
    open, read, adopt, show,
    onChange(callback) { onChange = callback; },
    get: key => documents.get(key),
    async syncTabs(retained, editors) {
      for (const [key, doc] of documents) {
        doc.displayed = editors.has(key);
        doc.managed ||= doc.displayed;
        doc.retained = doc.displayed || retained.has(key);
        if (doc.managed && !doc.pending && !doc.retained) await release(key, doc);
      }
    },
    services: {
      MainThreadDocumentContentProviders: {
        $registerTextContentProvider(handle, scheme) { providers.set(handle, scheme); },
        $unregisterTextContentProvider(handle) { providers.delete(handle); },
        $onVirtualDocumentChange: update,
      },
      MainThreadFileSystem: {
        $ensureActivation(scheme) {
          if (scheme !== 'file' && lookup(fileSystems, scheme) === undefined) return activate('onFileSystem:' + scheme);
        },
        $registerFileSystemProvider(handle, scheme, capabilities) {
          fileSystems.set(handle, scheme);
          return providerInfo(scheme, capabilities);
        },
        $unregisterProvider(handle) {
          const scheme = fileSystems.get(handle);
          if (fileSystems.delete(handle)) return providerInfo(scheme, null);
        },
        async $onFileSystemChange(handle, events) {
          for (const { resource, type } of events) {
            if (fileSystems.get(handle) === resource.scheme && type !== FileChangeType.DELETED) await update(resource);
          }
        },
      },
    },
  };
}

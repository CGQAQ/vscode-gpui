import { URI } from 'vs/base/common/uri.js';
import { FileChangeType } from 'vs/platform/files/common/files.js';
import { detectMode } from './modes.mjs';

// Extension-owned URIs stay inside Code - OSS. They must never reach the
// native local-file save/edit path, even when their URI path looks absolute.
export function createVirtualDocuments({ ext, activate, change }) {
  const providers = new Map();
  const fileSystems = new Map();
  const documents = new Map();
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
      return bytes ? value.buffer : value.toString();
    }
  }

  async function open(resource) {
    const uri = URI.revive(resource);
    return adopt(uri, await read(uri));
  }

  async function adopt(uri, text, diff = false) {
    if (typeof text !== 'string') throw new Error('No content for ' + uri.scheme + ' document');
    if (!documents.has(uri.toString())) {
      documents.set(uri.toString(), { uri, text, version: 1, diff });
      await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta({ addedDocuments: [{
        uri, versionId: 1, lines: text.split(/\r\n|\r|\n/), EOL: text.includes('\r\n') ? '\r\n' : '\n',
        languageId: detectMode(uri.path, text) || 'plaintext', isDirty: false, encoding: 'utf8',
      }] });
    } else if (diff) await update(uri, text);
    return uri;
  }

  async function update(resource, text) {
    const uri = URI.revive(resource);
    const doc = documents.get(uri.toString());
    if (!doc) return;
    text ??= await read(uri);
    if (typeof text !== 'string' || text === doc.text) return;
    const delta = change(doc.text, text);
    doc.text = text;
    await ext.ExtHostDocuments.$acceptModelChanged(uri, {
      versionId: ++doc.version, changes: [delta], eol: text.includes('\r\n') ? '\r\n' : '\n',
    }, false);
  }

  return {
    open, read, adopt,
    get: key => documents.get(key),
    async releaseDiffs(retained) {
      const removedDocuments = [];
      for (const [key, doc] of documents) {
        if (!doc.diff || retained.has(key)) continue;
        documents.delete(key);
        removedDocuments.push(doc.uri);
      }
      if (removedDocuments.length) await ext.ExtHostDocumentsAndEditors.$acceptDocumentsAndEditorsDelta({ removedDocuments });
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

import { URI } from 'vs/base/common/uri.js';

/**
 * Links such as `code-gpui://publisher.name/path`, which an extension
 * handles. The user decides before the extension starts or gets a link.
 */
export function createAppLinks({ ext, request, send, activate, extensions }) {
  const handlers = new Map();
  const handle = id => [...handlers].find(([, own]) => own === id)?.[0];
  return {
    async open(resource) {
      const uri = URI.revive(resource);
      const id = (uri.authority ?? '').toLowerCase();
      if (!/^[\w-]+\.[\w-]+$/.test(id)) return false;
      const found = extensions.find(item => item.identifier.value.toLowerCase() === id);
      if (!found) {
        send({ type: 'message', level: 'info', text: `No extension opens this link, because ${id} is not installed or not enabled.` });
        return false;
      }
      const name = String(found.displayName || found.name || id);
      if (!(await request({ type: 'extensionUri', id, name, url: uri.toString() })).ok) return false;
      await activate('onUri:' + id);
      const target = handle(id);
      if (target === undefined) return false;
      await ext.ExtHostUrls.$handleExternalUri(target, uri);
      return true;
    },
    service: {
      $registerUriHandler(target, extensionId) { handlers.set(target, extensionId.value.toLowerCase()); },
      $unregisterUriHandler(target) { handlers.delete(target); },
      $createAppUri(uri) {
        if (handle((uri.authority ?? '').toLowerCase()) === undefined) throw new Error('No URI handler registered');
        return uri;
      },
    },
  };
}

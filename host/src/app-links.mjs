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
      if (id === 'file' || id === 'settings' || !id && uri.path.startsWith('extension/')) {
        // The window asks before it opens a path. The others only show something.
        send({ type: 'appLink', url: uri.toString() });
        return true;
      }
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
        // A browser hands the link to the app, and this brings it back to the same window.
        const window = process.env.CODE_GPUI_WINDOW;
        if (!window) return uri;
        const own = URI.revive(uri);
        return own.with({ query: (own.query ? own.query + '&' : '') + 'windowId=' + window });
      },
    },
  };
}

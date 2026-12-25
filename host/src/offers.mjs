// What conditions of menus and shortcuts ask about the providers that an
// editor has, besides those that lead to other places.
const names = {
  $registerCompletionsProvider: 'editorHasCompletionItemProvider',
  $registerCodeLensSupport: 'editorHasCodeLensProvider',
  $registerDocumentHighlightProvider: 'editorHasDocumentHighlightProvider',
  $registerDocumentSymbolProvider: 'editorHasDocumentSymbolProvider',
  $registerInlayHintsProvider: 'editorHasInlayHintsProvider',
  $registerSignatureHelpProvider: 'editorHasSignatureHelpProvider',
};

export function createOffers(providers) {
  const all = new Map(Object.values(names).map(name => [name, new Map()]));
  let changed = () => {};
  return {
    onChange(listener) { changed = listener; },
    contexts: doc => Object.fromEntries([...all].map(([name, registry]) => [name, !!doc && providers(registry, doc).length > 0])),
    /** The same services, which note the providers as well. */
    watch(services) {
      const watched = { ...services, $unregister(handle) {
        for (const registry of all.values()) registry.delete(handle);
        return services.$unregister(handle);
      } };
      for (const [id, name] of Object.entries(names)) {
        watched[id] = (handle, selector, ...rest) => {
          all.get(name).set(handle, selector);
          changed();
          return services[id](handle, selector, ...rest);
        };
      }
      return watched;
    },
  };
}

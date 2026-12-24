/** The object of Node.js. Browser extensions always get it. */
export const nodeNavigator = globalThis.navigator;

/**
 * Node.js has a global `navigator` too, but extensions often take it for the
 * sign of a browser. As in VS Code, they only get it if the user wants that.
 * The log names each file that looks for it.
 */
export function hideNavigator(log) {
  const files = new Set();
  Object.defineProperty(globalThis, 'navigator', {
    get() {
      if (files.size >= 100) return undefined;
      const file = new Error().stack?.split('\n')[2]?.trim().replace(/^at (?:.*\()?|(?::\d+)*\)?$/g, '');
      if (file && !files.has(file)) {
        files.add(file);
        log(`[warning] ${file} looked for the global navigator, which is only there with extensions.supportNodeGlobalNavigator.`);
      }
      return undefined;
    },
  });
}

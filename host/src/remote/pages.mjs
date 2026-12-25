// Pages of extensions on another computer. VS Code gives the files of a page
// addresses that only its own workbench knows, and the extension writes them
// into the page and its messages. Here they become the ones of this window.
import { URI } from 'vs/base/common/uri.js';
import { asWebviewUri, webviewGenericCspSource } from '../webview-uri.mjs';

const address = /https:\/\/([a-z][\w.-]*)(?:\+|%2B)([\w-]*)\.vscode-resource\.vscode-cdn\.net(?=[/\\"'`\s)<>;,?#]|$)/gi;

/** As `asWebviewUri` of VS Code writes it into the name of a host. */
const decode = text => text.replace(/-([0-9a-f]{4})/gi, (_, code) => String.fromCharCode(parseInt(code, 16)));

/** `text` is a page, or a message for it. */
export function ownAddresses(text) {
  return text.replace(address, (whole, scheme, authority) => {
    // Files of this computer are none of its business.
    if (scheme === 'file') return whole;
    return asWebviewUri(URI.from({ scheme, authority: decode(authority), path: '/' })).toString().slice(0, -1);
  }).replaceAll('https://*.vscode-cdn.net', webviewGenericCspSource);
}

const texts = new Set(['MainThreadWebviews.$setHtml', 'MainThreadWebviews.$postMessage', 'MainThreadEditorInsets.$setHtml', 'MainThreadEditorInsets.$postMessage']);

/** The service for pages, for extensions over there. */
export function withOwnAddresses(name, service) {
  if (![...texts].some(text => text.startsWith(name + '.'))) return service;
  return new Proxy({}, {
    get(_, method) {
      const call = service[method];
      if (typeof method !== 'string' || typeof call !== 'function') return call;
      if (!texts.has(name + '.' + method)) return (...args) => service[method](...args);
      return (handle, text, ...more) => service[method](handle, ownAddresses(text), ...more);
    },
  });
}

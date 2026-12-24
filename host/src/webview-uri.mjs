import { URI } from 'vs/base/common/uri.js';

// Wry exposes the custom protocol as an HTTPS origin in WebView2.
const windows = process.platform === 'win32';
const origin = windows
  ? { scheme: 'https', authority: 'vscode-resource.local' }
  : { scheme: 'vscode-resource', authority: 'local' };
export const webviewGenericCspSource = windows ? 'https://' + origin.authority : 'vscode-resource:';
// A page has one origin for everything, so the files of other file systems
// have a folder there. The window asks the host for them.
const provided = '/.gpui-fs/';

export function isLocalResource(resource) {
  if (resource.scheme !== 'file') return false;
  // URI.file puts the '?' of an extended Windows drive path in the authority.
  // Only local drives qualify, excluding UNC shares and device paths.
  if (windows) return (!resource.authority || resource.authority === '?') && /^\/[a-z]:\//i.test(resource.path);
  return !resource.authority;
}

/** Whether the files of a file system of an extension are there for pages. */
export const isProvidedResource = ({ scheme }) => !['file', 'http', 'https'].includes(scheme);

export function asWebviewUri(resource) {
  if (isLocalResource(resource)) return resource.with(origin);
  if (!isProvidedResource(resource)) return resource;
  const { scheme, authority, path } = resource;
  return resource.with({ ...origin, path: provided + scheme + '/' + encodeURIComponent(authority) + path });
}

/** The file behind an address that `asWebviewUri` made of it. */
export function providedResource(address) {
  const uri = URI.parse(address);
  if (!uri.path.startsWith(provided)) return;
  const [scheme, authority, ...path] = uri.path.slice(provided.length).split('/');
  // The browser has already resolved these, so nobody needs them.
  if (path.some(part => part === '.' || part === '..' || part.includes('\\'))) return;
  return URI.from({ scheme, authority: decodeURIComponent(authority), path: '/' + path.join('/'), query: uri.query });
}

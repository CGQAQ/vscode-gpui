// Wry exposes the custom protocol as an HTTPS origin in WebView2.
const windows = process.platform === 'win32';
const origin = windows
  ? { scheme: 'https', authority: 'vscode-resource.local' }
  : { scheme: 'vscode-resource', authority: 'local' };
export const webviewGenericCspSource = windows ? 'https://' + origin.authority : 'vscode-resource:';

export function isLocalResource(resource) {
  if (resource.scheme !== 'file') return false;
  // URI.file puts the '?' of an extended Windows drive path in the authority.
  // Only local drives qualify, excluding UNC shares and device paths.
  if (windows) return (!resource.authority || resource.authority === '?') && /^\/[a-z]:\//i.test(resource.path);
  return !resource.authority;
}

export function asWebviewUri(resource) {
  return isLocalResource(resource) ? resource.with(origin) : resource;
}

export const webviewGenericCspSource = 'vscode-resource:';

export function asWebviewUri(resource) {
  return resource.scheme === 'file' && !resource.authority
    ? resource.with({ scheme: 'vscode-resource', authority: 'local' })
    : resource;
}

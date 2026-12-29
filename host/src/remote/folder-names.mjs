// What extensions call the places of their folders, and how they want paths
// from there written.
import { MarkdownString } from 'vs/base/common/htmlContent.js';
import { isVirtualResource } from 'vs/platform/workspace/common/virtualWorkspace.js';
import { say } from '../words.mjs';

const unsupported = 'workbench.extensions.action.listWorkspaceUnsupportedExtensions';

/** `workspace` has the folders of this window as extensions see them. */
export function createFolderNames({ workspace, labels, send }) {
  let last = '[]';
  const virtual = () => workspace.folders.map(({ uri }) => uri).filter(isVirtualResource);
  function tell() {
    const places = new Map(virtual().map(uri => [uri.with({ path: '/', query: null, fragment: null }).toString(), uri]));
    const folders = [...places].map(([uri, folder]) => ({ uri, ...labels.style(folder) }));
    const text = JSON.stringify(folders);
    if (text === last) return;
    last = text;
    send({ type: 'folderNames', folders });
  }
  labels.onDidChange(tell);
  tell();
  return {
    tell,
    /** What the name in the status bar says about itself. */
    tip() {
      const [uri] = virtual();
      const name = uri && labels.host(uri);
      if (!name) return;
      const tip = new MarkdownString('', { isTrusted: true, supportThemeIcons: true });
      const own = labels.hostTip(uri);
      if (own) tip.appendMarkdown(own);
      else tip.appendText(say`Editing on ${name}`);
      return tip.appendMarkdown(`\n\nSome [features are not available](command:${unsupported}) for resources located on a virtual file system.`);
    },
  };
}

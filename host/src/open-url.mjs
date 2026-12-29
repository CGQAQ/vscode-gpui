import { CancellationToken } from 'vs/base/common/cancellation.js';
import { URI } from 'vs/base/common/uri.js';
import { profileFile, replaceState } from './profile-files.mjs';
import { say } from './words.mjs';

export const openUrl = 'workbench.action.url.openUrl';

// Asks for an address and starts with the last one of this workspace.
export function createOpenUrl({ ui, open, file, send }) {
  function last() {
    try {
      const { url } = JSON.parse(profileFile(file).text);
      return typeof url === 'string' ? url : '';
    } catch { return ''; }
  }
  const refuse = text => send({ type: 'message', level: 'error', text });

  async function run() {
    const typed = await ui.services.MainThreadQuickOpen.$input(
      { prompt: say('URL to open'), value: last() }, false, CancellationToken.None);
    if (!typed?.trim()) return;
    const address = typed.trim();
    let uri;
    try { uri = URI.parse(address, true); } catch { return refuse('Not a URL: ' + address); }
    // A command is not a page, and a page could have asked to paste one here.
    if (['command', 'javascript', 'data'].includes(uri.scheme)) return refuse('Cannot open a URL that starts with ' + uri.scheme + ':');
    if (['http', 'https'].includes(uri.scheme) && !uri.authority) return refuse('Not a URL: ' + address);
    // It opens even if nobody can remember it.
    try { replaceState(file, { url: address }); } catch {}
    return open(uri, address);
  }
  return { run, contributions: [{ id: openUrl, title: 'Developer: Open URL' }] };
}

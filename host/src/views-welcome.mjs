import { parseLinkedText } from 'vs/base/common/linkedText.js';
import { parse } from 'vs/base/common/marshalling.js';
import { URI } from 'vs/base/common/uri.js';
import { statusParts } from './item-icons.mjs';

// The short names that VS Code accepts for its own views.
const views = new Map([
  ['explorer', 'workbench.explorer.emptyView'], ['debug', 'workbench.debug.welcome'],
  ['scm', 'workbench.scm'], ['testing', 'workbench.view.testing'],
]);

/** One entry per line. A line that is nothing but a link becomes a button. */
export function welcomeLines(contents, plain = text => [{ parts: statusParts(text) }]) {
  return contents.split('\n').map(line => line.trim()).filter(Boolean).map(line => {
    const { nodes } = parseLinkedText(line);
    const button = nodes.length === 1 && typeof nodes[0] !== 'string';
    return { button, nodes: nodes.flatMap(node => typeof node === 'string' ? plain(node)
      : { parts: button ? statusParts(node.label) : [{ text: node.label }], href: node.href, title: node.title }) };
  });
}

/** What an extension shows in views that are empty. */
export function welcomeContents(entries, label, proposals = []) {
  return entries.flatMap(entry => {
    const contents = label(entry?.contents);
    if (typeof entry?.view !== 'string' || typeof contents !== 'string') return [];
    let group, order;
    if (typeof entry.group === 'string' && entry.group && proposals.includes('contribViewsWelcome')) {
      const at = entry.group.lastIndexOf('@');
      group = at > 0 ? entry.group.slice(0, at) : entry.group;
      order = at > 0 ? Number(entry.group.slice(at + 1)) || undefined : undefined;
    }
    return [{ view: views.get(entry.view) ?? entry.view, group, order, lines: welcomeLines(contents),
      when: entry.when, enablement: entry.enablement }];
  });
}

function commandArguments(query) {
  if (!query) return [];
  for (const read of [() => decodeURIComponent(query), () => query]) {
    try {
      const args = parse(read());
      return Array.isArray(args) ? args : [args];
    } catch { /* VS Code runs the command without them. */ }
  }
  return [];
}

/** Follow a link that an extension put into an empty view. */
export async function openWelcomeLink(href, execute, openExternal) {
  const uri = URI.parse(href);
  if (uri.scheme === 'command') return execute(uri.path, commandArguments(uri.query));
  if (uri.scheme === 'file') return execute('vscode.open', [uri]);
  return openExternal(uri, href);
}

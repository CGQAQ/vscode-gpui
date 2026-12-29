// "Help and feedback" in Remote Explorer: pages and guides of extensions.
import { URI } from 'vs/base/common/uri.js';
import { say } from '../words.mjs';
import { ownAuthority, ownScheme } from './authorities.mjs';
import { HELP } from './explorer.mjs';

const OPEN = '~remote.help.open';
const rows = new Map([
  ['getStarted', [say('Get Started'), 'star']], ['documentation', [say('Read Documentation'), 'book']],
  ['issues', [say('Review Issues'), 'issues']], ['reportIssue', [say('Report Issue'), 'comment']],
]);

/** Whether one of the kinds that are shown is the window's own. */
export function fitting(entries, kinds, { authority, scheme }) {
  const starts = (text, names) => names.some(name => text.startsWith(name));
  if (authority) return kinds.some(kind => authority.startsWith(kind)) ? entries.find(({ remotes }) => starts(authority, remotes)) : undefined;
  if (scheme) return entries.find(({ remotes, virtual }) => virtual && scheme.startsWith(virtual) && kinds.some(kind => starts(kind, remotes)));
}

export function createRemoteHelp({ trees, help, guides, kinds, choose, open, run, patience = 500, place = { authority: ownAuthority(), scheme: ownScheme() } }) {
  if (!help.length) return new Map();
  const has = (entry, kind) => kind === 'reportIssue' || !!entry[kind];
  const shown = [...rows.keys()].filter(kind => help.some(entry => has(entry, kind)));
  const answers = new Map();

  /** The page, or the name of a guide. Commands say it only when somebody asks. */
  async function addressOf(entry, kind) {
    const value = entry[kind];
    if (typeof value === 'object' && typeof value?.id === 'string') {
      const guide = guides.find(guide => guide.id === entry.id + '#' + value.id);
      return guide ? { url: guide.id, about: guide.title } : { url: '' };
    }
    if (typeof value !== 'string') return { url: '' };
    if (URI.parse(value).authority) return { url: value };
    if (!answers.has(value)) {
      // Some commands never answer. A late answer counts the next time.
      const late = new Promise(resolve => setTimeout(resolve, patience, ''));
      const answer = Promise.resolve(run(value)).then(url => typeof url === 'string' ? url : '');
      answer.then(url => { if (url) answers.set(value, url); }, () => {});
      return { url: await Promise.race([answer, late]) };
    }
    return { url: answers.get(value) };
  }
  async function show(entry, kind) {
    const { url } = await addressOf(entry, kind);
    if (kind === 'reportIssue' && !url) return run('workbench.action.openIssueReporter', [entry.id]);
    if (kind === 'getStarted' && !/^https?:/.test(url)) return url && run('workbench.action.openWalkthrough', url);
    return url && open(url);
  }
  async function press(kind) {
    const entries = help.filter(entry => has(entry, kind));
    const own = fitting(entries, kinds(), place) ?? (entries.length === 1 ? entries[0] : undefined);
    if (own) return show(own, kind);
    const items = await Promise.all(entries.map(async entry => {
      // A command that fails takes nothing from the others.
      const { url, about = url } = kind === 'reportIssue' ? { url: '' } : await addressOf(entry, kind).catch(() => ({ url: '' }));
      return { label: entry.name, description: about, entry };
    }));
    const useful = items.filter(({ description }) => kind === 'reportIssue' || description);
    if (!useful.length) return;
    const answer = await choose({ placeholder: say('Select url to open'), items: useful });
    if (answer?.chosen?.[0]) return show(answer.chosen[0].entry, kind);
  }

  trees.add(HELP, shown.map(kind => {
    const [label, id] = rows.get(kind);
    return { handle: kind, label: { label }, collapsibleState: 0, themeIcon: { id }, command: { id: OPEN, arguments: [kind] } };
  }));
  return new Map([[OPEN, press]]);
}

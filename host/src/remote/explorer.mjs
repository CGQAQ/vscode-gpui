// The views that extensions have for other computers and for folders without a
// disk. All of them are in Remote Explorer, which shows those of one kind.
import { say } from '../words.mjs';
import { ownAuthority, ownScheme } from './authorities.mjs';

/** The container's name in a manifest, and the one of its commands. */
const NAME = 'remote';
export const CONTAINER = 'workbench.view.remote', HELP = '~remote.helpPanel';
const SHOW = 'workbench.action.remoteExplorer.show.', KEY = 'workbench/remote.explorerType';

const texts = value => [value ?? []].flat().filter(text => typeof text === 'string' && text);
const kindsOf = ({ remoteName, remoteAuthority, virtualWorkspace }) => ({
  remotes: texts(remoteName || remoteAuthority), virtual: texts(virtualWorkspace)[0],
});

/** Whether a manifest may put views into a container (viewsExtensionPoint.ts). */
export const mayHaveViews = (container, manifest) =>
  container !== NAME || !!manifest.enabledApiProposals?.includes('contribViewsRemote');

/** What such a view says about its place. The user can't move it to another one. */
export const remoteView = (container, view) => container === NAME
  ? { fixed: true, group: texts(view.group)[0], ...kindsOf(view) } : {};

/** The help that extensions have for their kind of computer. */
export function remoteHelp(extensions) {
  return extensions.flatMap(({ enabledApiProposals, contributes, identifier, displayName }) => {
    const help = contributes?.remoteHelp;
    if (!enabledApiProposals?.includes('contribRemoteHelp') || !(help?.documentation || help?.getStarted || help?.issues)) return [];
    const { getStarted, documentation, issues, reportIssue } = help;
    return [{ id: identifier.value, name: displayName || identifier.value, getStarted, documentation, issues, reportIssue, ...kindsOf(help) }];
  });
}

/** Lists of computers come first, then what is in them. Help is almost at the end. */
function placeOf(group = '') {
  if (/^targets@\d+$/.test(group)) return -1000;
  const details = /^details(?:@(\d+))?$/.exec(group);
  if (details) return Number(details[1] ?? 0) - 500;
  return /^help(@\d+)?$/.test(group) ? -10 : Infinity;
}

export function compareRemoteViews(a, b) {
  const [first, second] = [placeOf(a.group), placeOf(b.group)];
  if (first !== second) return first < second ? -1 : 1;
  return !a.group || !b.group || a.group === b.group ? 0 : a.group < b.group ? -1 : 1;
}

/** Puts the views in order and adds the one for help. Without any, there is no container. */
export function addRemoteExplorer(views, help) {
  const own = [...views].filter(([, view]) => view.container === NAME);
  if (help.length) own.push([HELP + '.focus', { viewId: HELP, title: say('Help and feedback'), tree: true, extensionId: 'code-gpui.remote',
    container: NAME, collapsed: true, ...remoteView(NAME, { group: 'help@50' }) }]);
  if (!own.length) return;
  for (const [id] of own) views.delete(id);
  for (const [id, view] of own.sort(([, a], [, b]) => compareRemoteViews(a, b))) views.set(id, view);
  return [NAME, { id: CONTAINER, title: say('Remote Explorer'), location: 'activitybar', icon: '$(remote-explorer)' }];
}

/** The commands that the window lists. */
export const remoteCommands = views => [...views.values()].some(view => view.container === NAME)
  ? [{ id: CONTAINER, title: 'View: Show Remote Explorer' },
    ...views.has(HELP + '.focus') ? [{ id: HELP + '.focus', title: 'Show Help and feedback' }] : []] : [];

/** Which kind of computer the container shows. */
export function createRemoteExplorer({ views, storage, log, changed, authority = ownAuthority(), scheme = ownScheme() }) {
  const targets = [...views.values()].filter(view => view.container === NAME && view.group?.startsWith('targets') && view.remotes.length);
  let chosen = [], options = [];

  function kept(shared) {
    try { return texts(JSON.parse(storage.$initializeExtensionStorage(shared, KEY) ?? 'null')); } catch { return []; }
  }
  function choose(remotes) {
    if (chosen[0] === remotes[0]) return false;
    chosen = remotes;
    // Another folder starts with the last choice, wherever it was made.
    for (const shared of [false, true]) {
      try { storage.$setValue(shared, KEY, remotes); } catch (error) { log(error.message); }
    }
    return true;
  }
  /** The window's own computer or folder comes first, then the last choice. */
  function usual() {
    if (authority) return [authority.split('+')[0]];
    if (scheme) return [scheme];
    const here = kept(false);
    return here.length ? here : kept(true);
  }

  return {
    commands: () => options.map(view => SHOW + view.remotes[0]),
    chosen: () => chosen,
    key: () => chosen[0] ?? '',
    /** Looks at the conditions again. Says whether that made a choice, which others depend on. */
    settle(matches) {
      const before = options.length;
      options = targets.filter((view, at) => matches(view.when)
        && targets.findIndex(other => other.remotes[0] === view.remotes[0] && matches(other.when)) === at);
      if (options.length <= before) return false;
      const kinds = usual();
      const found = options.findLast(view => view.remotes.some(name => kinds.includes(name)) || kinds.includes(view.virtual));
      return !!found && choose(found.remotes);
    },
    /** Views without a kind are always there. */
    hides: ({ container, remotes }) => container === NAME && !!chosen.length && !!remotes.length && !chosen.includes(remotes[0]),
    /** A view that somebody opens brings those of its kind along. */
    reveal(view) {
      if (view && this.hides(view) && choose(view.remotes)) changed();
    },
    run(id) {
      if (!id.startsWith(SHOW)) return false;
      const view = options.find(({ remotes }) => remotes[0] === id.slice(SHOW.length));
      if (!view) throw new Error('No remote of this kind: ' + id.slice(SHOW.length));
      if (choose(view.remotes)) changed();
      return true;
    },
    /** The container also says what it can show. */
    told: containers => containers.map(container => container.id !== CONTAINER || !options.length ? container : {
      ...container, choices: options.map(({ remotes, title }) => ({ id: SHOW + remotes[0], title, chosen: remotes[0] === chosen[0] })),
    }),
  };
}

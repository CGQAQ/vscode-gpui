// How the Testing view shows tests: as a tree or a list, by place, state or
// duration, and without those that somebody has hidden. The rules are those of
// TreeSorter, ListProjection and TestExclusions.
import { stripIcons } from 'vs/base/common/iconLabels.js';
import { compareFileNames } from 'vs/base/common/comparers.js';
import { URI } from 'vs/base/common/uri.js';
import { cmpPriority, maxPriority } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestResultState as State } from 'vs/workbench/contrib/testing/common/testTypes.js';

const MODE = 'workbench/testing.viewMode', SORTING = 'workbench/testing.viewSorting', HIDDEN = 'workbench/excludedTestItems';
const modes = ['tree', 'list'], sortings = ['location', 'status', 'duration'];
const uriOf = item => String(URI.revive(item.uri));

/** The states and times of groups, which have those of their tests. */
export function groupResults(children, results) {
  const states = new Map(), times = new Map();
  function visit({ extId }) {
    const own = results.get(extId);
    let state = own?.state ?? State.Unset, sum;
    for (const child of children.get(extId) ?? []) {
      visit(child);
      state = maxPriority(state, states.get(child.extId));
      const time = times.get(child.extId);
      if (time !== undefined) sum = (sum ?? 0) + time;
    }
    states.set(extId, state);
    times.set(extId, own?.duration ?? sum);
  }
  children.get(undefined)?.forEach(visit);
  return { states, times };
}

/** The rows at the top. A controller without tests has none, and the only one with tests says nothing. */
export function topOf(children) {
  const full = (children.get(undefined) ?? []).filter(({ extId }) => children.has(extId));
  return full.length === 1 ? { only: full[0].extId, rows: children.get(full[0].extId) } : { rows: full };
}

export function testView({ storage, changed }) {
  function read(key, fits, fallback) {
    try {
      const saved = JSON.parse(storage.$initializeExtensionStorage(false, key) ?? 'null');
      if (fits(saved)) return saved;
    } catch { /* It is damaged. The next choice replaces it. */ }
    return fallback;
  }
  let mode = read(MODE, saved => modes.includes(saved), 'tree');
  let sorting = read(SORTING, saved => sortings.includes(saved), 'location');
  let hidden = new Set(read(HIDDEN, saved => Array.isArray(saved) && saved.every(id => typeof id === 'string'), []));

  function set(key, value) {
    storage.$setValue(false, key, value);
    changed();
  }

  function hide(next) {
    hidden = next;
    set(HIDDEN, [...hidden]);
  }

  return {
    get mode() { return mode; },
    get sorting() { return sorting; },
    get isList() { return mode === 'list'; },
    /** What conditions ask about the view. */
    get contexts() {
      return { 'testing.explorerViewMode': mode === 'list' ? 'list' : 'true', 'testing.explorerViewSorting': sorting };
    },
    showAs(next) {
      if (modes.includes(next) && next !== mode) set(MODE, mode = next);
    },
    sortBy(next) {
      if (sortings.includes(next) && next !== sorting) set(SORTING, sorting = next);
    },
    get hidden() { return hidden; },
    hide(ids) { if (ids.some(id => !hidden.has(id))) hide(new Set([...hidden, ...ids])); },
    unhide(ids) { if (ids.some(id => hidden.has(id))) hide(new Set([...hidden].filter(id => !ids.includes(id)))); },
    unhideAll() { if (hidden.size) hide(new Set()); },
    /** The order below one group. */
    compare({ states, times }) {
      const state = ({ extId }) => states.get(extId) ?? State.Unset;
      const time = ({ extId }) => times.get(extId) || 0;
      return (a, b) => {
        const own = sorting === 'duration' ? time(b) - time(a) : sorting === 'status' ? cmpPriority(state(a), state(b)) : 0;
        if (own) return own;
        const same = !!(a.uri && b.uri && a.range && b.range) && uriOf(a) === uriOf(b);
        const lines = same ? a.range.startLineNumber - b.range.startLineNumber : 0;
        if (lines) return lines;
        // The order of the extension counts for tests of the same line.
        return same && !a.sortText && !b.sortText ? 0 : compareFileNames(a.sortText || a.label, b.sortText || b.label);
      };
    },
    /** `children` maps each test to its items. A list has all tests that have none right below their controller. */
    arrange(children) {
      if (mode !== 'list') return { children, groups: new Map() };
      const roots = (children.get(undefined) ?? []).filter(({ extId }) => children.has(extId));
      const list = new Map([[undefined, roots]]), groups = new Map();
      for (const { extId: root } of roots) {
        const found = [], queue = children.get(root).map(item => [item, []]);
        for (const [item, names] of queue) {
          const below = children.get(item.extId);
          if (below) queue.push(...below.map(child => [child, [...names, stripIcons(item.label).trim()]]));
          else {
            found.push(item);
            groups.set(item.extId, names.join(' › '));
          }
        }
        list.set(root, found);
      }
      return { children: list, groups };
    },
  };
}

// Which tests the Testing view shows while its filter has text. Code - OSS
// reads the text; the rules are those of its TestsFilter.
import { Event } from 'vs/base/common/event.js';
import { extUriBiasedIgnorePathCase as extUri } from 'vs/base/common/resources.js';
import { fuzzyContains } from 'vs/base/common/strings.js';
import { URI } from 'vs/base/common/uri.js';
import { TestExplorerFilterState, TestFilterTerm as Term } from 'vs/workbench/contrib/testing/common/testExplorerFilterState.js';
import { isFailedState } from 'vs/workbench/contrib/testing/common/testingStates.js';
import { TestItemExpandState as Expand, TestResultState as State } from 'vs/workbench/contrib/testing/common/testTypes.js';

const Exclude = 0, Inherit = 1, Include = 2;

export function testFilter() {
  const state = new TestExplorerFilterState({ get() {}, store() {}, onDidChangeValue: () => Event.None });
  let files = [];

  function set({ text = '', fuzzy = false, file, open = [] }) {
    state.setText(text);
    state.fuzzy.value = fuzzy;
    const doc = state.isFilteringFor(Term.CurrentDoc);
    const opened = state.isFilteringFor(Term.OpenedFiles);
    files = (opened ? open : doc ? [file] : []).filter(Boolean).map(uri => URI.parse(uri));
  }

  function byText(names) {
    const globs = state.globList;
    if (!globs.length) return Include;
    // A test is found by its own name or by that of a parent.
    for (const name of names) {
      let found = globs[0].include ? Inherit : Include;
      for (const { include, text } of globs) {
        if (state.fuzzy.value ? fuzzyContains(name, text) : name.includes(text)) found = include ? Include : Exclude;
      }
      if (found !== Inherit) return found;
    }
    return Inherit;
  }

  function byState(value) {
    if (state.isFilteringFor(Term.Failed)) return isFailedState(value) ? Include : Inherit;
    if (state.isFilteringFor(Term.Executed)) return value === State.Unset ? Inherit : Include;
    return Include;
  }

  function byTags(tags = []) {
    return (!state.includeTags.size || tags.some(tag => state.includeTags.has(tag)))
      && tags.every(tag => !state.excludeTags.has(tag)) ? Include : Inherit;
  }

  // `children` maps a test to its items, `undefined` to the controllers.
  function visible({ nodes, children, states, hidden = new Set() }) {
    const hides = hidden.size > 0 && !state.isFilteringFor(Term.Hidden);
    const shown = new Set();
    const nearby = new Map();
    function near(item) {
      let found = nearby.get(item.extId);
      if (found === undefined) {
        const uri = URI.revive(item.uri);
        found = !!uri && files.some(file => extUri.isEqualOrParent(file, uri))
          && (!!item.range || nodes.get(item.extId)?.expand === Expand.Expandable
            || (children.get(item.extId) ?? []).some(near));
        nearby.set(item.extId, found);
      }
      return found;
    }
    function visit(item, parents) {
      if (hides && hidden.has(item.extId)) return false;
      const names = [item.label.toLowerCase(), ...parents];
      const found = Math.min(byText(names), files.length && !near(item) ? Inherit : Include,
        byState(states.get(item.extId) ?? State.Unset), byTags(item.tags));
      if (found === Exclude) return false;
      let any = found === Include;
      for (const child of children.get(item.extId) ?? []) any = visit(child, names) || any;
      if (any) shown.add(item.extId);
      return any;
    }
    for (const item of children.get(undefined) ?? []) visit(item, []);
    return shown;
  }

  return { set, visible, get active() { return !!state.text.value.trim(); } };
}

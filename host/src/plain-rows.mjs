// Places whose commands get no arguments, with what is true there.
const known = {
  'viewContainer/title': { viewContainer: 'workbench.view.debug' },
  'titleBar': {},
  'issue/reporter': {},
  'mergeEditor/result/title': { isMergeEditor: true, isMergeResultEditor: true },
  'editor/inlineCompletions/actions': { inlineSuggestionVisible: true },
};

export function plainRows(places) {
  for (const [name, values] of Object.entries(known)) places.add(name, () => ({ values, args: [] })).fix([values]);
}

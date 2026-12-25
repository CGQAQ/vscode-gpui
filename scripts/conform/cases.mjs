// Turn recorded tests into plain inputs: text, language rules, options,
// selections and the ids of commands. cases.mjs OUT RECORD...
import { readFileSync, writeFileSync } from 'node:fs';
const [out, ...files] = process.argv.slice(2);
const ids = {
  CopyLinesCommand: c => c._isCopyingDown ? 'editor.action.copyLinesDownAction' : 'editor.action.copyLinesUpAction',
  MoveLinesCommand: c => c._isMovingDown ? 'editor.action.moveLinesDownAction' : 'editor.action.moveLinesUpAction',
  SortLinesCommand: c => c.descending ? 'editor.action.sortLinesDescending' : 'editor.action.sortLinesAscending',
  BlockCommentCommand: () => 'editor.action.blockComment',
  LineCommentCommand: c => ['editor.action.commentLine', 'editor.action.addCommentLine', 'editor.action.removeCommentLine'][c._type],
  ShiftCommand: c => c._opts.isUnshift ? 'outdent' : 'editor.action.indentLines',
  MoveCaretCommand: c => c._isMovingLeft ? 'editor.action.moveCarretLeftAction' : 'editor.action.moveCarretRightAction',
  IndentationToSpacesCommand: () => 'editor.action.indentationToSpaces',
  IndentationToTabsCommand: () => 'editor.action.indentationToTabs',
};
const settings = (own, c) => {
  const set = {};
  if (own._insertSpace === false) set['editor.comments.insertSpace'] = false;
  if ('_autoIndent' in own) set['editor.autoIndent'] = ['none', 'keep', 'brackets', 'advanced', 'full'][own._autoIndent];
  if (own._opts?.useTabStops === false) set['editor.useTabStops'] = false;
  if (own._ignoreEmptyLines === false) set['editor.comments.ignoreEmptyLines'] = false;
  return set;
};
// The mouse, the clipboard and the input of another writing system.
const skipped = new Set(['_moveTo', '_moveToSelect', '_wordSelect', '_wordSelectDrag', '_lineSelect', '_lineSelectDrag', 'columnSelect', 'cut', 'compositionType', 'startComposition', 'endComposition']);
const list = [], left = {};
for (const file of files) for (const c of JSON.parse(readFileSync(file))) {
  const steps = [];
  let known = c.text; // what the kept steps lead to
  const add = (s, step) => {
    steps.push({ ...before.text !== known && { text: before.text }, from: before.selections, ...step, test: s.to });
    known = s.to?.text;
  };
  const options = { ...c.options, ...c.tabs.trim === false && { trimAutoWhitespace: false } };
  let before = { text: c.text, selections: c.start }, why;
  for (const s of c.steps) {
    const cls = s.class?.replace(/^_/, '');
    if (['undo', 'redo'].includes(s.run) && before.text !== known) { why = s.run + ' after another edit'; break; }
    if (skipped.has(s.run)) { if (/omposition/.test(s.run)) { why = s.run; break; } }
    else if (s.run) add(s, { run: s.run, args: s.args });
    else if (s.edit && ids[cls]) {
      Object.assign(options, settings(s.own));
      const o = s.own._opts;
      if (o) c.tabs = { size: o.tabSize, indent: o.indentSize, spaces: o.insertSpaces };
      add(s, { run: ids[cls](s.own) });
    } else if (s.edit || s.model) {
      if (s.model === 'updateOptions' && steps.length) { why = 'model options'; break; }
      if (!steps.length && s.to) c.text = known = s.to.text;
    }
    else if (s.options) { why = 'options'; break; }
    if (!s.to) { why = s.error; break; }
    before = s.to;
  }
  if (steps.length > 300) { why = 'too long'; steps.length = 0; }
  if (why) left[why] = (left[why] ?? 0) + 1;
  if (steps.length) list.push({ name: c.file.split('/').at(-1).replace('.test.ts', '') + ': ' + c.name, language: c.language, rules: c.rules, tabs: c.tabs, options, text: c.text, steps });
}
writeFileSync(out, JSON.stringify(list, null, 1));
console.log(list.length, 'cases,', list.reduce((n, c) => n + c.steps.length, 0), 'steps; left out', left);

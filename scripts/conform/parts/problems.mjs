// Filters over a few problems, for the tree and the table of the Problems view.
import { ObjectTreeModel } from 'vs/base/browser/ui/tree/objectTreeModel.ts';
import { extUri } from 'vs/base/common/resources.ts';
import { URI } from 'vs/base/common/uri.ts';
import { FilterOptions } from 'vs/workbench/contrib/markers/browser/markersFilterOptions.ts';
import { MarkersModel } from 'vs/workbench/contrib/markers/browser/markersModel.ts';
import { MarkersTable } from 'vs/workbench/contrib/markers/browser/markersTable.ts';
import { Filter } from 'vs/workbench/contrib/markers/browser/markersTreeViewer.ts';

const kinds = { error: 8, warn: 4, info: 2 };
const items = [
  ['src/app.ts', 'info', 7, 'The import can be shorter.', 'eslint', 'prefer-short', ['src/lib/util.ts', 'util was exported here'], ['README.md', 'The guide says so']],
  ['src/app.ts', 'error', 12, "Cannot find name 'foo'.", 'ts', '2304'],
  ['src/app.ts', 'warn', 3, "'bar' is declared but never used.", 'ts', '6133'],
  ['src/lib/util.ts', 'warn', 1, 'Missing semicolon.', 'eslint', 'semi'],
  ['test/app.test.ts', 'error', 5, "Type 'A' is not assignable to type 'B'.\nTypes of property 'size' are different.", 'ts', '2322'],
  ['README.md', 'warn', 1, 'First line should be a heading', 'Markdown Lint', 'MD041'],
  ['Lib/Other.js', 'warn', 2, 'Unexpected console statement.', 'eslint', 'no-console'],
  ['Lib/Other.js', 'error', 2, 'Parsing error: foo [bar], baz', undefined, undefined],
  ['docs/file10.txt', 'info', 1, 'Unknown word: colour', 'spell', undefined],
  ['docs/file9.txt', 'info', 1, 'Unknown word: Größe', 'spell', undefined],
];
const texts = [
  '', 'foo', 'FOO', 'util', 'utl', 'appts', 'app', 'a', 'ts', '.ts', '*.ts', '*.js', '*.{js,md}', 'src', 'src/', 'src/**', '**/lib', '**/lib/**', 'lib', 'Lib', 'Other.js',
  'other.js', 'util.ts', 'src/lib', 'src/lib/util.ts', 'readme.md', 'README', 'eslint', 'esl', 'lint', 'mark lint', '2304', '23', 'no-con', 'is not', 'types of', 'type size',
  'not type', 'heading', 'colour', 'größe', 'grosse', 'here', 'guide', 'foo, bar', 'foo [bar], baz', 'app, util', '*.ts, *.js', '!*.ts', '!*.ts, !*.md', '*.ts, !src', '!src', '!src/**',
  '!foo', '!! foo', '! foo', '!is', '!here', '!eslint', '@source:ts', '@source:TS foo', '@source:eslint @source:ts', '!@source:eslint', '!@source:eslint !@source:ts', '@source:ts !@source:ts',
  '@source:"Markdown Lint"', '@source:"markdown lint" first', '@source:markdown', '*.ts @source:ts', '@source:ts, foo', 'foo@source:ts', '!*.ts @source:eslint', '[', 'file?.txt', 'file1*', 'docs/file*', ',', '!', '  foo  ',
];
const every = [true, true, true];
const inputs = [...texts.map(text => [text, every]),
  ...['', 'foo', '*.ts', 'app', 'here', '!foo'].flatMap(text => [[false, true, true], [true, false, false], [true, true, false]].map(shows => [text, shows]))];

const file = path => URI.file('/work/' + path);
const name = uri => uri.path.slice('/work/'.length);
const markers = items.map(([path, kind, line, message, source, code, ...related], at) => ({
  at, resource: file(path), owner: 'test', severity: kinds[kind], message, source, code,
  startLineNumber: line, startColumn: 1, endLineNumber: line, endColumn: 9,
  relatedInformation: related.map(([path, message]) => ({ resource: file(path), message, startLineNumber: 1, startColumn: 1, endLineNumber: 1, endColumn: 2 })),
}));
const model = new MarkersModel();
model.setResourceMarkers([...Map.groupBy(markers, marker => name(marker.resource))].map(([path, own]) => [file(path), own]));
const tree = model.resourceMarkers.map(file => ({
  element: file, children: file.markers.map(marker => ({ element: marker, children: marker.relatedInformation.map(element => ({ element })) })),
}));
const services = { extUri };
const places = matches => (matches ?? []).map(({ start, end }) => [start, end]);

const cases = inputs.map(([text, [errors, warnings, infos]]) => {
  const options = () => new FilterOptions(text, [], warnings, errors, infos, services);
  const shown = new ObjectTreeModel('problems', { filter: new Filter(options()) });
  shown.setChildren(null, tree);
  const rows = [], marks = {};
  for (const file of shown.getNode().children.filter(node => node.visible)) {
    if (file.filterData) marks[name(file.element.resource)] = places(file.filterData.uriMatches);
    for (const node of file.children.filter(node => node.visible)) {
      const { at } = node.element.marker;
      const related = node.children.flatMap((child, index) => child.visible ? [index] : []);
      rows.push(related.length ? [at, ...related] : at);
      if (node.filterData) marks[at] = [node.filterData.lineMatches, [node.filterData.sourceMatches], [node.filterData.codeMatches]].map(lists => lists.map(places));
    }
  }
  const kindsShown = [errors, warnings, infos].flatMap((shows, kind) => shows ? [[8, 4, 2][kind]] : []);
  let table;
  // The table forgets the hidden kinds for files that a pattern names. The tree does not.
  MarkersTable.prototype.reset.call({
    filterOptions: options(), table: { splice: (_, __, items) => { table = items.map(item => item.marker).filter(({ severity }) => kindsShown.includes(severity)).map(({ at }) => at); } },
    labelService: { getUriLabel: name },
  }, model.resourceMarkers);
  const hidden = [errors, warnings, infos].flatMap((shows, kind) => shows ? [] : [kind]);
  return { text, ...(hidden.length && { hidden }), rows, ...(Object.keys(marks).length && { marks }), table };
});
process.stdout.write(JSON.stringify({ items, cases }));

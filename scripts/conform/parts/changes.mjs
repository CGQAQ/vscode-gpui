// The order of changed files in Source Control and in its graph, and the
// folders that share a row.
import assert from 'node:assert/strict';
import { URI } from 'vs/base/common/uri.js';
import { ResourceTree } from 'vs/base/common/resourceTree.js';
import { compress } from 'vs/base/browser/ui/tree/compressedObjectTreeModel.js';
import { SCMTreeSorter } from 'vs/workbench/contrib/scm/browser/scmViewPane.js';
import { SCMHistoryTreeSorter } from 'vs/workbench/contrib/scm/browser/scmHistoryViewPane.js';
import { ViewMode } from 'vs/workbench/contrib/scm/common/scm.js';
import { basename } from 'vs/base/common/resources.js';
import { dice, some } from './dice.mjs';

const root = URI.file('/project');

function run({ files }) {
  const changes = files.map(([path, tooltip]) => ({ type: 'resource', path, sourceUri: URI.joinPath(root, path), decorations: { tooltip } }));
  const list = key => {
    const sorter = new SCMTreeSorter(() => ViewMode.List, () => key);
    return [...changes].sort((a, b) => sorter.compare(a, b)).map(change => change.path);
  };
  const sorter = new SCMTreeSorter(() => ViewMode.Tree, () => 'path');
  const tree = new ResourceTree({}, root);
  for (const change of changes) tree.add(change.sourceUri, change);
  // As in the data source and the delegate of the view.
  const inside = node => [...node.children].map(node => node.element && node.childrenCount === 0 ? node.element : node)
    .sort((a, b) => sorter.compare(a, b)).map(element => ResourceTree.isResourceNode(element)
      ? { element, incompressible: !element.parent?.parent, children: inside(element) } : { element, incompressible: true, children: [] });
  const rows = [];
  const show = (items, depth) => {
    for (const { element: { elements }, children } of items) {
      rows.push(' '.repeat(depth) + (ResourceTree.isResourceNode(elements[0]) ? elements.map(node => node.name).join('/') + '/' : basename(elements[0].sourceUri)));
      show(children, depth + 1);
    }
  };
  show(inside(tree.root).map(compress), 0);
  const graph = new SCMHistoryTreeSorter(() => ViewMode.List), path = list('path');
  const commit = changes.map(change => ({ type: 'historyItemChangeViewModel', path: change.path, historyItemChange: { uri: change.sourceUri } }));
  assert.deepEqual(commit.sort((a, b) => graph.compare(a, b)).map(change => change.path), path);
  return { files, path, name: list('name'), status: list('status'), tree: rows };
}

const states = ['Modified', 'Deleted', 'Index Added', 'Untracked'];
// The files of scmHistoryViewPane.test.ts come first.
const cases = [{ files: ['Hausgeist.UnitTests/Tests.cs', 'Hausgeist/Program.cs', 'Zeta.md', 'alpha.md', 'docs/readme.md'].map(path => [path, 'Modified']) }];
const folders = ['src', 'Src2', 'part2', 'part10', 'a-b', 'a_b', 'ab', '.github', 'über', 'Zoo', 'x y'];
const names = ['main.rs', 'Main.rs', 'main.test.rs', 'a1.txt', 'a01.txt', 'a10.txt', 'a2.txt', '.env', '_x.md', 'README', 'readme', 'é.txt', 'e.txt', 'f.txt', 'x-1.js', 'x_1.js'];
for (const seed of some('CONFORM_CHANGES', '1,24')) {
  const roll = dice(seed * 104729), files = new Map();
  for (let count = 2 + roll(9); count--;) {
    const path = Array.from({ length: roll(4) }, () => folders[roll(folders.length)]);
    files.set([...path, names[roll(names.length)]].join('/'), states[roll(states.length)]);
  }
  cases.push({ files: [...files] });
}
console.log(JSON.stringify({ cases: cases.map(run) }));
process.exit();

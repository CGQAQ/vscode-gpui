// Filters over a few discussions in the Comments view.
import { ObjectTreeModel } from 'vs/base/browser/ui/tree/objectTreeModel.ts';
import { URI } from 'vs/base/common/uri.ts';
import { FilterOptions } from 'vs/workbench/contrib/comments/browser/commentsFilterOptions.ts';
import { CommentsModel } from 'vs/workbench/contrib/comments/browser/commentsModel.ts';
import { Filter } from 'vs/workbench/contrib/comments/browser/commentsTreeViewer.ts';

// A file, a line, a state, and who said what.
const threads = [
  ['notes.txt', 1, 'unresolved', ['Ada', 'Rename this value'], ['Lin', 'Done']],
  ['notes.txt', 7, 'resolved', ['Lin', 'Typo']],
  ['main.rs', 0, '', ['Ada', 'Why? The CommentThread has it.']],
  ['main.rs', 4, 'unresolved', ['Bo', 'Use *all* of them\nor none'], ['Ada', 'Größe?']],
  ['TestView.ts', 2, 'resolved', ['alex', 'This comment is a cat.']],
  ['TestView.ts', 9, 'unresolved', ['alex', 'This comment is a dog.']],
];
const texts = [
  '', 'cat', 'CAT', 'LIN', 'rename*value', 'value*rename', 'ntxt', 'notes', 'tv', 'testv', 'view.ts', '!ada', '! notes', '!', '!!cat', 'ct', 'cth', 'CT', 'comment dog', 'comment is',
  'this dog', 'größe', 'grösse', '*all*', 'or none', 'them or', 'rs', '.rs', 'mrs', 'xyz', '!xyz', '  cat  ', 'a', 'rn', 'x', 'bo', 'dne', 'ty', '?', '.',
];

const model = new CommentsModel();
model.setCommentThreads('owner', 'owner', 'Review', threads.map(([file, line, state, ...comments], at) => ({
  at, threadId: String(at), resource: URI.file('/p/' + file).toString(), range: { startLineNumber: line + 1 },
  state: { unresolved: 0, resolved: 1 }[state], comments: comments.map(([userName, body]) => ({ userName, body })),
})));
const tree = model.resourceCommentThreads.map(element => ({ element, children: element.commentThreads.map(element => ({ element })) }));
function shown(text, resolved, unresolved) {
  const rows = new ObjectTreeModel('comments', { filter: new Filter(new FilterOptions(text, resolved, unresolved)) });
  rows.setChildren(null, tree);
  const at = [];
  const walk = node => {
    if (node.element?.thread && node.visible) at.push(node.element.thread.at);
    node.children.forEach(walk);
  };
  walk(rows.getNode());
  return at.sort((a, b) => a - b);
}
const states = [[true, true], [false, true], [true, false], [false, false]];
const inputs = texts.flatMap(text => (['', 'cat', 'notes', '!ada'].includes(text) ? states : states.slice(0, 1)).map(state => [text, ...state]));
console.log(JSON.stringify({ threads, cases: inputs.map(input => [...input, shown(...input)]) }));
process.exit();

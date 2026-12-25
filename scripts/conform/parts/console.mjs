// The Debug Console: what it makes of the output of a program, its filter, and
// the colors in its lines.
import { URI } from 'vs/base/common/uri.ts';
import { handleANSIOutput } from 'vs/workbench/contrib/debug/browser/debugANSIHandling.ts';
import { ReplFilter } from 'vs/workbench/contrib/debug/browser/replFilter.ts';
import { ReplGroup, ReplModel, ReplOutputElement } from 'vs/workbench/contrib/debug/common/replModel.ts';
import { registerColors } from 'vs/workbench/contrib/terminal/common/terminalColorRegistry.ts';

registerColors();
const esc = '\x1b[', severity = { stdout: 1, console: 2, stderr: 3 };
const settings = { collapseIdenticalLines: true, maximumLines: 10000 };
const session = { getId: () => '1' };
const place = name => name && { lineNumber: 3, column: 1, source: { name, uri: URI.file('/work/' + name) } };

/** The lines of a console. A letter says where one comes from, `+` opens a group and `-` closes it. */
function lines(events, options) {
  const model = new ReplModel({ getValue: () => ({ console: { ...settings, ...options } }) });
  for (const [kind, text, source] of events) {
    if (kind === '+' || kind === '>') model.startGroup(session, text, kind === '+', place(source));
    else if (kind === '-') model.endGroup();
    else model.appendToRepl(session, { output: text, sev: severity[kind], source: place(source) });
  }
  const found = [];
  const walk = (elements, depth) => {
    for (const item of elements) {
      if (item instanceof ReplGroup) {
        found.push([depth, item.name, 1]);
        walk(item.getChildren(), depth + 1);
      } else if (item instanceof ReplOutputElement) found.push([depth, item.value, item.count]);
    }
  };
  walk(model.getReplElements(), 0);
  return found;
}
const many = (kind, ...texts) => texts.map(text => [kind, text]);
const logs = [
  [[['stderr', 'first line\n'], ...many('stderr', 'second line ', 'third line ', 'fourth line'), ['console', '1']]],
  [many('stdout', '1\n', '2', '3\n4', '5\n', '6')],
  [many('stdout', 'first line\n', 'first line\n', 'first line\n', 'second line\n', 'second line\n', 'third line\n')],
  [many('stdout', 'first line\n', 'first line\n', 'first line\n', 'second line\n'), { collapseIdenticalLines: false }],
  [[['stdout', 'first global line'], ['+', 'group_1'], ...many('stdout', 'first line in group', 'second line in group'), ['>', 'group_2'],
    ...many('stdout', 'first line in subgroup', 'second line in subgroup'), ['-'], ['stdout', 'third line in group'], ['-'], ['stdout', 'second global line']]],
  [many('stdout', '1', '1', '1', '\n')],
  [many('stdout', '5', '5', '\n')],
  [many('stdout', 'hello\nhello\n')],
  [many('stdout', 'test\n', 'test\ntest\n')],
  [many('stdout', 'a\n', 'a', '\n', 'a', '\na\nb', '\nb\n')],
  [many('stdout', 'a\r\n', 'a\r\n', 'a\n', 'a\r', '\nb')],
  [many('stdout', '\n', '\n', 'x\n', '\n')],
  [[['stdout', 'a'], ['stderr', 'b'], ['stdout', 'c\n'], ['stderr', 'd\n']]],
  [[['stdout', 'a\n'], ['stderr', 'a\n'], ['stderr', 'a\n'], ['console', 'a\n']]],
  [[['stdout', 'a\n', 'one.js'], ['stdout', 'a\n', 'one.js'], ['stdout', 'a\n', 'two.js'], ['stdout', 'a\n']]],
  [[['stdout', 'a', 'one.js'], ['stdout', 'b\n', 'two.js']]],
  [many('stdout', '1\n2\n3\n4\n5\n', '6\n'), { maximumLines: 3 }],
  [many('stdout', 'a\nb', 'c\nd\n', 'd\n'), { collapseIdenticalLines: false }],
  [many('stdout', 'old\n', `${esc}2J`, 'new\n')],
  [many('stdout', 'old\n', `gone${esc}2Jkept\n`, 'new\n')],
  [many('stdout', 'one\n', `a${esc}2Jb${esc}2Jc`)],
  [[['stdout', 'a\n'], ['+', 'g'], ['stdout', 'a\n'], ['stdout', 'a\n'], ['-'], ['stdout', 'a\n']]],
  [[['stdout', 'open'], ['+', 'g'], ['stdout', 'in\n'], ['-'], ['stdout', 'on\n']]],
  [[['-'], ['stdout', 'a\n'], ['+', 'g'], ['-'], ['-'], ['stdout', 'b\n']]],
];

const shown = ['first line', 'second line', 'GET /cats 200', 'GET /cats 404', 'getUserName failed', 'app.js: [object, Array]', 'Größe', '!bang', 'a.c', 'abc', ''];
const queries = ['', 'first', '!first', 'first, line', 'line, !second', '!second, line', '!line', 'smth', 'LINE', 'get*200', 'get', 'gun', 'gUN', 'userName', 'cats 4', '\\!bang', '!bang', 'a.c',
  '[object, array]', '{first,second} line', ' , ', 'größe', 'grö', '*', 'a*c', 'sl', 'fl', '?', '!get, !line', 'first,,404', 'GC', 'line,', 'f l'];
const filters = queries.map(text => {
  const filter = new ReplFilter();
  filter.filterQuery = text;
  return [text, shown.flatMap((line, at) => filter.filter(new ReplOutputElement(session, 'id', line, 1), 1) ? [at] : [])];
});

/** The parts of a text with the names of their styles and their colors. */
function parts(text, longest) {
  const found = [], create = document.createElement;
  document.createElement = () => ({ appendChild: item => found.push(item) });
  try {
    handleANSIOutput(text, { linkify: text => ({ text, style: {} }) }, undefined, undefined, { type: 2 }, longest);
  } finally {
    document.createElement = create;
  }
  const names = { color: 'fg', backgroundColor: 'bg', textDecorationColor: 'line' };
  return found.map(({ text, className, style }) => [text, className.split(' ').filter(name => name && !name.endsWith('colored')).map(name => name.slice('code-'.length)).sort().join(' '),
    Object.fromEntries(Object.entries(style).map(([key, value]) => [names[key], value.replace(/^var\(--vscode-debug-ansi-terminal.ansi(\w+)\)$/, '$1')]))]);
}
const all = [...Array(110).keys()];
const colored = [
  'plain', '', `${esc}31mred`, `${esc}31mred${esc}0m plain`, `${esc}1;31mbold red${esc}22mred`, `${esc}31;1;4mall${esc}24mless`, `${esc}m`, `a${esc}mb`, `${esc}31m${esc}mplain`,
  ...all.map(code => `${esc}${code}mx`),
  `${esc}1m1${esc}2m2${esc}3m3${esc}4m4${esc}5m5${esc}6m6${esc}7m7${esc}8m8${esc}9m9${esc}21m21${esc}22m22${esc}23m23${esc}24m24${esc}25m25${esc}27m27${esc}28m28${esc}29m29${esc}0m0`,
  `${esc}73ma${esc}74mb${esc}75mc`, `${esc}53ma${esc}55mb`, `${esc}11ma${esc}19mb${esc}20mc${esc}23md${esc}10me`, `${esc}4ma${esc}21mb${esc}4mc`,
  ...[0, 1, 7, 8, 9, 15, 16, 17, 21, 46, 100, 196, 231, 232, 244, 255, 256, 300].flatMap(color => [38, 48, 58].map(kind => `${esc}${kind};5;${color}mx`)),
  `${esc}38;2;1;2;3mx`, `${esc}48;2;100;200;255mx`, `${esc}58;2;100;200;255mx`, `${esc}38;2;1;2mx`, `${esc}38;2;1;2;256mx`, `${esc}38;2;1;2;3;4mx`, `${esc}38;2;1;2;3;1mx`, `${esc}38;5mx`, `${esc}38mx`,
  `${esc}38;7;1mx`, `${esc}38;5;9;1mx`, `${esc}1;38;5;9mx`, `${esc}38:5:9mx`, `${esc}38;5;-1mx`,
  `${esc}31;42ma${esc}7mb${esc}7mc${esc}27md${esc}27me`, `${esc}7ma${esc}31mb${esc}27mc`, `${esc}31ma${esc}7mb${esc}0mc${esc}7md`, `${esc}34;44ma${esc}39mb${esc}49mc${esc}59md`,
  `${esc}58;5;3;4ma${esc}0mb`, `${esc}58;5;3ma${esc}4mb${esc}0mc${esc}4md`,
  `a${esc}2Kb`, `a${esc}1;2Hb`, `a${esc}10Ab`, `a${esc}?25lb`, `a${esc}?25hb`, `a${esc}Xb${esc}0mc`, `a${esc}`, `a${esc}31`, `a\x1bb`, `a\x1b]0;title\x07b`, `${esc}31;;1mx`, `${esc};31mx`, `${esc}31;mx`,
  `${esc}999mx`, `${esc}31;999mx`, `${esc}1;999mx`, `${esc}031mx`, `${esc}1;2;3;4;5;6;7;8;9mx`, `${esc}1;44;33mx`, `${esc}0;31mx`, `${esc}00mx`, `${esc}01;32mx`, `${esc}01;32m${esc}Kx`, `${esc}92;1mx`,
  `${esc}100;30mx`, `${esc}1;100mx`, `${esc}60mx`, `${esc}26mx`, `${esc}50mx`, `${esc}56;1mx`, `${esc}1;56mx`, `${esc}90;107mx`,
];

/** Of each line only five letters are shown. */
const shortened = ['abcde', 'abcdef', 'abcdefghi', 'abcdef\nabc\nabcdefg\n', '\n\nabcdef', `abc${esc}31mdefg${esc}0mhi`, `${esc}31mabcde${esc}32mf${esc}0mg`, `${esc}31mabcdef\nab${esc}0mc`,
  `abcdefg${esc}1mhi\nx`, 'abcd🐈', 'abc🐈d', '🐈🐈🐈', 'äöüßéè', `abcde${esc}31m`, `abcde${esc}31mf\n${esc}0mg`, 'abcde\r\nab'];

process.stdout.write(JSON.stringify({ shown, cases: [
  ...queries.map((filter, at) => ({ filter, shows: filters[at][1] })),
  ...colored.map(styled => ({ styled, parts: parts(styled) })),
  ...shortened.map(styled => ({ styled, room: 5, parts: parts(styled, 5) })),
  ...logs.map(([events, options]) => ({ events, ...options, lines: lines(events, options) })),
] }));

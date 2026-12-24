import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import test from 'node:test';
import { commandLine, promptLine, word } from '../src/tasks/quoting.mjs';

const same = value => value;
const line = (shell, command, args, own) => commandLine({ command: word(command), args: args.map(word) }, same, shell, own);

test('a command and its arguments get the quotes of their shell', () => {
  const args = ['plain', 'two words', { value: 'a $b', quoting: 'weak' }, { value: "it's", quoting: 'escape' }, { value: 'x' }];
  assert.equal(line('/bin/bash', 'run', args), "run plain 'two words' \"a $b\" it\\'s 'x'");
  assert.equal(line('pwsh.exe', 'run', args), "run plain 'two words' \"a $b\" it`'s 'x'");
  assert.equal(line('C:\\Windows\\cmd.exe', 'run', args.slice(0, 2)), 'run plain "two words"');
  // Quotes of one's own stay, and a blank inside of them needs no others.
  assert.equal(line('zsh', 'run', ['"a b"', "--name='a b'", 'a\\ b']), "run \"a b\" --name='a b' a\\ b");
  assert.equal(line('pwsh', 'my tool', ['x']), "& 'my tool' x");
  assert.equal(line('bash', { value: 'my tool', quoting: 'escape' }, []), 'my\\ tool');
  // A whole line is for the shell alone.
  assert.equal(line('bash', 'make all && echo "done"', []), 'make all && echo "done"');
  assert.equal(line('bash', 'make all', ['-j4']), "'make all' -j4");
});

test('a task can describe the quotes of its shell', () => {
  const own = { escape: { escapeChar: '^', charsToEscape: ' &' }, strong: '|', weak: '%' };
  assert.equal(line('odd', 'run', ['a b', { value: 'a &b', quoting: 'escape' }, { value: 'c', quoting: 'weak' }], own), 'run |a b| a^ ^&b %c%');
  assert.equal(line('odd', 'run', [{ value: 'a b', quoting: 'escape' }], { escape: '~' }), 'run a~ b');
});

test('words of tasks.json are texts, lists or have a kind of quotes', () => {
  assert.equal(word(['a', 'b']), 'a b');
  assert.deepEqual(word({ value: ['a', 'b'], quoting: 'Weak' }), { value: 'a b', quoting: 3 });
  assert.equal(word({ value: '' }), undefined);
  assert.equal(word(4), undefined);
});

test('strong quotes keep a text as it is', { skip: process.platform !== 'win32' }, () => {
  const script = 'process.stdout.write(JSON.stringify(process.argv.slice(1)))';
  const texts = ["a 'b' $(echo c) & d", 'say "hi"', 'ends with \\', '“typographic” ‘ones’'];
  const args = ['-e', script, '--', ...texts].map(value => ({ value, quoting: 'strong' }));
  const shell = 'powershell.exe';
  const text = line(shell, { value: process.execPath, quoting: 'strong' }, args);
  assert.deepEqual(JSON.parse(execFileSync(shell, ['-NoProfile', '-NonInteractive', '-Command', text], { encoding: 'utf8' })), texts);
});

test('variables of a line for the Command Prompt come from the task', () => {
  assert.equal(promptLine('"%Name%" %other% %PATH:~0,3%', { NAME: 'a b' }), '"a b" %other% %PATH:~0,3%');
});

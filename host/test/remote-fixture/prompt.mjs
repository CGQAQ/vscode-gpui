// A shell for terminals of the test server that tells where its prompt is, as
// the scripts of VS Code let PowerShell and Bash do. They sign what they say
// with a secret of the terminal. This one keeps no history.
import { readFileSync } from 'node:fs';

const { stdin, stdout } = process;
const mark = text => stdout.write(`\x1b]633;${text}\x07`);
const sign = text => mark(`${text};${process.env.VSCODE_NONCE}`);
const escaped = text => text.replace(/[\\;]/g, char => '\\x' + char.charCodeAt(0).toString(16));
const plain = text => text.trim().replace(/^(['"])(.*)\1$/, '$2');
const programs = {
  cd: folder => process.chdir(folder),
  cat: file => stdout.write(readFileSync(file, 'utf8').replaceAll('\n', '\r\n')),
  echo: text => stdout.write(text + '\r\n'),
};
let line = '';

function prompt() {
  line = '';
  sign('P;Cwd=' + escaped(process.cwd()));
  mark('A');
  stdout.write('$ ');
  mark('B');
}

function run() {
  const [, name, rest] = /^(\S*)\s*(.*)$/.exec(line);
  stdout.write('\r\n');
  sign('E;' + escaped(line));
  mark('C');
  let code = 0;
  try {
    if (name) programs[name](plain(rest));
  } catch (error) {
    stdout.write(error.message + '\r\n');
    code = 1;
  }
  mark('D;' + code);
  prompt();
}

stdin.setRawMode?.(true);
stdin.setEncoding('utf8');
stdin.on('data', text => {
  for (const char of text.replace(/\x1b(\[[\d;?]*[ -/]*[@-~]|O.)?/g, '')) {
    if (char === '\r') run();
    else if (char === '\x03') {
      stdout.write('^C\r\n');
      mark('D');
      prompt();
    } else if (char === '\x7f' || char === '\b') {
      if (line) stdout.write('\b \b');
      line = line.slice(0, -1);
    } else if (char >= ' ') {
      line += char;
      stdout.write(char);
    }
  }
});
prompt();

// A program for terminals of the test server. It does one thing for each line
// that it reads, on every system in the same way.
import { createInterface } from 'node:readline';

const { env } = process;
const tasks = {
  env: name => console.log(`${name}=${env[name] ?? ''}`),
  folder: () => console.log(`in ${process.cwd()}`),
  print: text => console.log(text),
  later: text => setTimeout(() => console.log(text), 1500),
  size: size => console.log(`now ${size}`),
  title: text => process.stdout.write(`\x1b]0;${text}\x07`),
  flood: count => console.log('x'.repeat(Number(count))),
  exit: code => process.exit(Number(code)),
};
console.log(`${env.CODE_GPUI_SIDE} ${env.TERMINAL_SIZE} ${process.argv.slice(2).join(' ')}`.trimEnd());
for await (const line of createInterface({ input: process.stdin })) {
  const [name, ...words] = line.split(' ');
  tasks[name]?.(words.join(' '));
}

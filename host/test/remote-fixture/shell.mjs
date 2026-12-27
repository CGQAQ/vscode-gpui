// A program for terminals of the test server. It does one thing for each line
// that it reads, on every system in the same way.
import { existsSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import { text } from 'node:stream/consumers';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const { env } = process;
/** Ask the window with this terminal, as `code` of the server does. */
const post = order => new Promise((done, failed) => {
  const headers = { 'content-type': 'application/json', accept: 'application/json' };
  const asked = request({ socketPath: env.VSCODE_IPC_HOOK_CLI, path: '/', method: 'POST', headers }, done);
  asked.on('error', failed).end(JSON.stringify(order));
});
const tasks = {
  env: name => console.log(`${name}=${env[name] ?? ''}`),
  folder: () => console.log(`in ${process.cwd()}`),
  print: text => console.log(text),
  later: text => setTimeout(() => console.log(text), 1500),
  size: size => console.log(`now ${size}`),
  title: text => process.stdout.write(`\x1b]0;${text}\x07`),
  flood: count => console.log('x'.repeat(Number(count))),
  exit: code => process.exit(Number(code)),
  async code(json) {
    const order = JSON.parse(json), marker = order.waitMarkerFilePath;
    if (marker) writeFileSync(marker, '');
    const answer = await post(order), said = JSON.parse(await text(answer));
    console.log(`code ${answer.statusCode} ${said}`);
    while (marker && existsSync(marker)) await delay(50);
    if (marker) console.log('code goes on');
  },
};
console.log(`${env.CODE_GPUI_SIDE} ${env.TERMINAL_SIZE} ${process.argv.slice(2).join(' ')}`.trimEnd());
for await (const line of createInterface({ input: process.stdin })) {
  const [name, ...words] = line.split(' ');
  tasks[name]?.(words.join(' '));
}

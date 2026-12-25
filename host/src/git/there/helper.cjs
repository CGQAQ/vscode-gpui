// Git starts this when somebody has to type a password or to write a message.
// It only brings the question to the extension beside it, and the answer back.
const { connect } = require('node:net');
const { resolve } = require('node:path');

const { CODE_GPUI_GIT_ADDRESS: address, CODE_GPUI_GIT_SECRET: secret } = process.env;
const [kind, text = ''] = process.argv.slice(2);

function fail(why) {
  if (why) console.error('Code GPUI: ' + why);
  process.exit(1);
}
if (!address || !secret || !kind) fail('No window has started this Git.');

let answer = '';
const socket = connect(address, () => socket.write(JSON.stringify({ secret, kind, text: kind === 'edit' ? resolve(text) : text.trimEnd() }) + '\n'));
socket.setEncoding('utf8').on('data', data => { answer += data; });
socket.on('error', error => fail(error.message));
socket.on('close', () => {
  let said;
  try { said = JSON.parse(answer).text; } catch { fail('The window is closed.'); }
  if (typeof said !== 'string') fail();
  if (kind !== 'edit') process.stdout.write(said + '\n');
});
// The end of Git does not end its helpers everywhere.
process.stdout.on('error', () => process.exit(1));

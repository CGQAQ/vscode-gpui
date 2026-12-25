// Starts the server of `build-server.mjs` on this computer. It stands for
// another computer, so it gets a home and folders of its own, and everything
// that runs there has CODE_GPUI_SIDE=there.
const { spawn } = require('node:child_process');
const { randomUUID } = require('node:crypto');
const { mkdirSync, realpathSync, writeFileSync } = require('node:fs');
const { join, parse } = require('node:path');

function environment(home, tmp) {
  // Nothing of the app that runs the test reaches the other side.
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(CODE_GPUI|VSCODE|NODE|ELECTRON|XDG|GIT)_/i.test(name)));
  const { root } = parse(home);
  return { ...env, CODE_GPUI_SIDE: 'there', HOME: home, USERPROFILE: home, TMPDIR: tmp, TMP: tmp, TEMP: tmp,
    HOMEDRIVE: root.replace(/[\\/]+$/, ''), HOMEPATH: '\\' + home.slice(root.length),
    APPDATA: join(home, 'AppData/Roaming'), LOCALAPPDATA: join(home, 'AppData/Local') };
}

/** `server` is the bundle, and `dir` an empty folder for the other side. */
exports.startServer = async function ({ server, dir, args = [] }) {
  const there = realpathSync.native(dir), files = join(there, 'files');
  const [home, tmp] = ['home', 'tmp'].map(name => join(there, name));
  for (const folder of [home, tmp, files]) mkdirSync(folder, { recursive: true });
  writeFileSync(join(files, 'side.txt'), 'there\n');
  const token = randomUUID();
  const child = spawn(process.execPath, [join(__dirname, 'leash.mjs'), join(server, 'out/server-main.js'),
    '--host=127.0.0.1', '--port=0', '--accept-server-license-terms', '--disable-telemetry',
    '--connection-token=' + token, '--server-data-dir=' + join(there, 'server'), ...args],
  { env: environment(home, tmp), cwd: home, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
  let log = '';
  const port = await new Promise((resolve, reject) => {
    const add = text => {
      log += text;
      const found = /Extension host agent listening on (\d+)/.exec(log);
      if (found) resolve(Number(found[1]));
    };
    child.stdout.setEncoding('utf8').on('data', add);
    child.stderr.setEncoding('utf8').on('data', add);
    child.on('error', reject);
    child.on('exit', code => reject(new Error(`The server ended with ${code}. ${log}`)));
  });
  return {
    host: '127.0.0.1', port, token, files, home, log: () => log,
    stop: () => new Promise(resolve => {
      if (child.exitCode !== null || child.signalCode !== null) return resolve();
      child.once('close', resolve);
      child.stdin.end();
    }),
  };
};

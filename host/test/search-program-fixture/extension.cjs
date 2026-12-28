// Extensions reach the search program of VS Code in several ways.
const vscode = require('vscode');
const { execFile } = require('node:child_process');
const { existsSync } = require('node:fs');
const { join } = require('node:path');

const name = process.platform === 'win32' ? 'rg.exe' : 'rg';
const { appRoot } = vscode.env;

/** The folders that extensions try, the oldest first. */
const folders = [
  'node_modules/vscode-ripgrep/bin', 'node_modules.asar.unpacked/vscode-ripgrep/bin',
  'node_modules/@vscode/ripgrep/bin', 'node_modules.asar.unpacked/@vscode/ripgrep/bin',
  `node_modules/@vscode/ripgrep-universal/bin/${process.platform}-${process.arch}`,
];

function module_(name) {
  for (const folder of ['node_modules.asar', 'node_modules']) {
    try { return require(`${appRoot}/${folder}/${name}`).rgPath; } catch {}
  }
}

/** Lines with TODO, as extensions for such notes read them. */
function find(program, folder) {
  return new Promise((done, fail) => execFile(program, ['--json', '--no-messages', '-e', '\\bTODO\\b', folder],
    { windowsHide: true }, (error, stdout) => {
      if (error && error.code !== 1) return fail(error);
      done(stdout.split('\n').filter(Boolean).map(line => JSON.parse(line)).filter(({ type }) => type === 'match')
        .map(({ data }) => `${data.path.text.slice(folder.length + 1)}:${data.line_number} ${data.lines.text.trim()}`));
    }));
}

exports.activate = context => {
  const found = folders.map(folder => join(appRoot, folder, name)).filter(existsSync);
  const [{ uri }] = vscode.workspace.workspaceFolders;
  const say = text => void vscode.window.showInformationMessage(text);
  context.subscriptions.push(vscode.commands.registerCommand('finder.find', async () => {
    const lines = found.length ? await find(found[0], uri.fsPath) : ['No search program'];
    say(lines.sort().join(', '));
  }), vscode.commands.registerCommand('finder.report', async () => say(JSON.stringify({
    modules: ['vscode-ripgrep', '@vscode/ripgrep', '@vscode/ripgrep-universal'].map(module_), found,
    lines: await Promise.all(found.map(async path => (await find(path, uri.fsPath)).sort())),
  }))));
};

// Extensions start the search program of VS Code from its folder, or ask one of
// its packages where it is. The names changed over the years, so there are
// several. Two of the packages have the program.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const modules = 'dist/node_modules/';
const program = platform => platform === 'win32' ? 'rg.exe' : 'rg';

/** Where the program is, below the folder of the host. */
export const searchPrograms = (platform, arch) => [
  modules + '@vscode/ripgrep/bin/' + program(platform),
  modules + `@vscode/ripgrep-universal/bin/${platform}-${arch}/` + program(platform),
];

const packages = {
  'vscode-ripgrep': "module.exports = require('@vscode/ripgrep');\n",
  '@vscode/ripgrep': path("'../bin'"),
  '@vscode/ripgrep-universal': path("'../bin', process.platform + '-' + process.arch"),
};

function path(folder) {
  return `const { join } = require('node:path');
exports.rgPath = join(__dirname, ${folder}, process.platform === 'win32' ? 'rg.exe' : 'rg');
`;
}

/** What names it. */
export const searchFiles = Object.keys(packages).flatMap(name =>
  ['package.json', 'lib/index.js'].map(file => modules + name + '/' + file));

export function buildSearch(version) {
  for (const [name, code] of Object.entries(packages)) {
    const about = {
      name, version, main: 'lib/index.js', license: 'BSD-3-Clause',
      description: 'The search program of Code GPUI, under a name that extensions know from VS Code',
    };
    for (const [file, text] of [['package.json', JSON.stringify(about, null, 2) + '\n'], ['lib/index.js', code]]) {
      const path = join(modules, name, file);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, text);
    }
  }
}

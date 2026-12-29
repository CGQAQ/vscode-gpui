import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const metadata = JSON.parse(readFileSync(0, 'utf8'));
const output = process.argv[2];
const root = metadata.packages.find(pkg => pkg.id === metadata.resolve.root);
const notices = [
  `Code GPUI ${root.version}`,
  '',
  readFileSync(join(import.meta.dirname, '../LICENSE'), 'utf8').trim(),
  '',
  '',
  'What others have made',
  '',
  'Code GPUI includes Code - OSS from Microsoft. See CODE-OSS-LICENSE.txt.',
  'The Node.js runtime and its bundled libraries are covered in Node-LICENSE.txt.',
  'Microsoft Codicons (https://github.com/microsoft/vscode-codicons) are embedded unmodified.',
  'See Codicons-LICENSE.txt (CC BY 4.0) and Codicons-LICENSE-CODE.txt.',
  'The signal sounds come from Code - OSS, converted to WAV. See CODE-OSS-LICENSE.txt.',
  'The extension host retains npm package licenses under Resources/host/node_modules.',
  'The language services use vscode-css-languageservice, vscode-html-languageservice,',
  'vscode-json-languageservice, vscode-markdown-languageservice, markdown-it,',
  'picomatch, vscode-uri and vscode-languageserver-textdocument (MIT).',
  'Their npm packages include license texts.',
  'The Markdown Editor uses @vscode/markdown-editor, KaTeX, micromark and other packages. Their licenses are in',
  'Resources/host/dist/markdown/markdown-editor-out/ThirdPartyNotices.txt.',
  'jschardet (LGPL 2.1 or later) is unmodified, in a folder of its own that you can replace:',
  'Resources/host/node_modules/jschardet. Its source is on https://github.com/aadsm/jschardet.',
  'The CSS and HTML formatters include js-beautify (MIT). See the CSS formatter source',
  'and vscode-html-languageservice/thirdpartynotices.txt for the license.',
  '@vscode/l10n 0.0.18, Copyright (c) Microsoft Corporation. MIT license text in CODE-OSS-LICENSE.txt.',
  '',
  'Rust dependencies for this platform, including build tools. All are unmodified, and their',
  'sources are on https://crates.io.',
];
const texts = new Map();
for (const pkg of metadata.packages) {
  if (pkg === root) continue;
  const name = `${pkg.name} ${pkg.version}`;
  notices.push(`${name}   ${pkg.license ?? pkg.license_file ?? ''}   ${pkg.repository ?? ''}`);
  const dir = dirname(pkg.manifest_path);
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isFile() || !/^(licen[sc]e|notice|copying)\b/i.test(entry.name)) continue;
    const text = readFileSync(join(dir, entry.name), 'utf8').trim();
    if (!texts.has(text)) texts.set(text, []);
    texts.get(text).push(name);
  }
}
for (const [text, names] of texts) notices.push('', names.join(', '), '', text);
writeFileSync(join(output, 'THIRD-PARTY-NOTICES.txt'), notices.join('\n') + '\n');
process.stdout.write(root.version);

// Make a setup program from the folder of scripts/package-windows.mjs. This
// needs Inno Setup 6. ISCC can name its compiler if it is somewhere else.
import { execFileSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { registry } from './file-types.mjs';
import { verify } from './windows-bundle.mjs';

const dist = resolve(import.meta.dirname, '../dist');
if (process.argv.length !== 2) throw new Error('Usage: node scripts/package-setup.mjs');
if (process.platform !== 'win32') throw new Error('Packaging requires Windows.');
const { version, arch } = verify(join(dist, 'Code GPUI'));
if (arch !== 'x64') throw new Error('The setup program is for x64 only.');
const compiler = process.env.ISCC ||
  join(process.env['ProgramFiles(x86)'] ?? '', 'Inno Setup 6', 'ISCC.exe');
if (!existsSync(compiler)) throw new Error('Install Inno Setup 6, or set ISCC to the path of ISCC.exe.');
// The script includes this one.
writeFileSync(join(dist, 'file-types.iss'), registry());
execFileSync(compiler, ['/Qp', '/DVersion=' + version, join(import.meta.dirname, 'windows-setup.iss')],
  { stdio: 'inherit', windowsHide: true });
console.log('Built ' + join(dist, `CodeGPUI-${version}-windows-x64-setup.exe`));

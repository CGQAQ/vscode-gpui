// The scripts that make a shell tell about its prompts and commands. The app
// starts its own shells with them, without the extension host.
import { cpSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { source } from './code-oss.mjs';

const scripts = join(source, 'src/vs/workbench/contrib/terminal/common/scripts');
const output = 'dist/terminal';

const names = {
  'shellIntegration.ps1': 'shellIntegration.ps1',
  'shellIntegration-bash.sh': 'shellIntegration-bash.sh',
  'shellIntegration.fish': 'shellIntegration.fish',
  // zsh finds these by their names in a folder of their own.
  'shellIntegration-env.zsh': 'zsh/.zshenv',
  'shellIntegration-profile.zsh': 'zsh/.zprofile',
  'shellIntegration-rc.zsh': 'zsh/.zshrc',
  'shellIntegration-login.zsh': 'zsh/.zlogin',
};

export function buildTerminal() {
  mkdirSync(output + '/zsh', { recursive: true });
  for (const [from, to] of Object.entries(names)) cpSync(join(scripts, from), join(output, to));
}

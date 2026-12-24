// Build the built-in from the same verified archive as the extension host.
// Keep vscode external so the normal extension loader injects its API.
import { build } from 'esbuild';
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename } from 'node:path';

const expand = 'editor.emmet.action.expandAbbreviation';
const output = 'dist/emmet';

/** The text of a file of the extension, with what differs here. */
export function read(path) {
  let contents = readFileSync(path, 'utf8');
  const replace = (before, after) => {
    if (contents.split(before).length !== 2) throw new Error('Review upstream Emmet adapter for ' + before);
    contents = contents.replace(before, after);
  };
  // Read legacy string paths without rewriting user or workspace settings on activation.
  if (basename(path) === 'util.ts') {
    replace('if (!extensionsPath) {', "if (typeof extensionsPath === 'string' && extensionsPath) extensionsPath = [extensionsPath];\n\tif (!extensionsPath) {");
  } else if (basename(path) === 'emmetCommon.ts') {
    replace('migrateEmmetExtensionsPath();',
      "context.subscriptions.push(vscode.commands.registerCommand('" + expand + "', expandEmmetAbbreviation));");
    // Let callers wait for the edit and snippet session to be installed.
    for (const call of ['expandEmmetAbbreviation(args);', 'wrapWithAbbreviation(args);']) {
      replace(call, 'return ' + call);
    }
  }
  return contents;
}

export async function buildEmmet(root, license) {
  const { name, displayName, description, version, publisher, engines, capabilities, activationEvents, contributes } =
    JSON.parse(readFileSync(root + '/package.json', 'utf8'));
  // In Code - OSS the editor registers the public command and the Tab
  // binding. The extension also exposes its own emmet.expandAbbreviation.
  contributes.commands.unshift({ command: expand, title: 'Expand Abbreviation', category: 'Emmet' });
  contributes.menus.commandPalette.unshift({ command: expand, when: 'activeEditor && !activeEditorIsReadonly' });
  contributes.keybindings = [{
    command: expand, key: 'tab', when: 'editorTextFocus && !editorReadonly && config.emmet.triggerExpansionOnTab',
  }];
  mkdirSync(output, { recursive: true });
  writeFileSync(output + '/package.json', JSON.stringify({
    name, displayName, description, version, publisher, engines, capabilities, activationEvents, contributes, main: './extension.cjs',
  }));
  copyFileSync(root + '/package.nls.json', output + '/package.nls.json');
  await build({
    entryPoints: [root + '/src/node/emmetNodeMain.ts'],
    outfile: output + '/extension.cjs',
    platform: 'node', format: 'cjs', target: 'node24', external: ['vscode'], tsconfigRaw: {}, bundle: true,
    // jsonc-parser's UMD entry resolves AMD modules dynamically.
    mainFields: ['module', 'main'],
    banner: { js: '/* Code - OSS Emmet\n' + license + '\n*/' },
    plugins: [{
      name: 'native-emmet-commands',
      setup(context) {
        context.onLoad({ filter: /[\\/]emmet[\\/]src[\\/](emmetCommon|util)\.ts$/ },
          ({ path }) => ({ contents: read(path), loader: 'ts' }));
      },
    }],
  });
}

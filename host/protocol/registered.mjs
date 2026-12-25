// What VS Code registers while it starts: default keys, entries of menus,
// settings and the names that conditions can ask. The pinned sources are bundled and loaded
// once for each system, with something in place of the browser that they expect.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { build } from 'esbuild';
import { source } from '../code-oss.mjs';

export const systems = { win32: 'Windows', darwin: 'Mac', linux: 'Linux' };

const entry = `
import { places } from 'registered:places';
import './vs/workbench/workbench.desktop.main.ts';
import { KeybindingsRegistry } from './vs/platform/keybinding/common/keybindingsRegistry.ts';
import { MenuRegistry, MenuId } from './vs/platform/actions/common/actions.ts';
import { ContextKeyExpr } from './vs/platform/contextkey/common/contextkey.ts';
import { KeyCodeUtils, ScanCodeUtils } from './vs/base/common/keyCodes.ts';
import { Registry } from './vs/platform/registry/common/platform.ts';
import { WorkbenchContributionsRegistry } from './vs/workbench/common/contributions.ts';
import { registerNotificationCommands } from './vs/workbench/browser/parts/notifications/notificationsCommands.ts';
import { TimelinePaneCommands } from './vs/workbench/contrib/timeline/browser/timelinePane.ts';
import { ViewsService } from './vs/workbench/services/views/browser/viewsService.ts';
globalThis.registered({
  KeybindingsRegistry, MenuRegistry, MenuId, ContextKeyExpr, KeyCodeUtils, ScanCodeUtils, places,
  contributions: WorkbenchContributionsRegistry.INSTANCE, registerNotificationCommands, TimelinePaneCommands, ViewsService,
  containers: Registry.as('workbench.registry.view.containers'), views: Registry.as('workbench.registry.view'),
  configuration: Registry.as('base.contributions.configuration'),
});
`;

// Which file registers something is only known while it does so.
const watched = `
export const places = { keys: new Map(), menus: new Map(), names: new Map(), commands: new Map() };
globalThis.noted = (kind, item) => {
  const stack = new Error().stack.split('\\n').slice(2).map(line => +/:(\\d+):\\d+\\)?$/.exec(line)?.[1]);
  places[kind].set(item, stack);
};
`;

const changes = [
  [/keybindingsRegistry\.ts$/, 'const remove = this._coreKeybindings.push({', 'const remove = this._coreKeybindings.push(note("keys", {', 'systemWide\n\t\t});', 'systemWide\n\t\t}));'],
  [/platform[\\/]actions[\\/]common[\\/]actions\.ts$/, 'appendMenuItem(id: MenuId, item: IMenuItem | ISubmenuItem): IDisposable {', 'appendMenuItem(id: MenuId, item: IMenuItem | ISubmenuItem): IDisposable {\n\t\tnote("menus", item);'],
  [/platform[\\/]contextkey[\\/]common[\\/]contextkey\.ts$/, 'this._defaultValue = defaultValue;', 'this._defaultValue = defaultValue;\n\t\tnote("names", { key, value: defaultValue, about: typeof metaOrHide === "object" ? metaOrHide.description : metaOrHide });'],
];
const note = '\nfunction note(kind, item) { (globalThis as any).noted?.(kind, item); return item; }\n';

/** Everything that VS Code registers on each system. */
export async function registered() {
  const folder = mkdtempSync(join(tmpdir(), 'code-gpui-registered-'));
  const src = resolve(source, 'src'), outfile = join(folder, 'vscode.mjs');
  try {
    await build({
      stdin: { contents: entry, resolveDir: src, loader: 'ts' }, outfile, logLevel: 'error',
      bundle: true, format: 'esm', platform: 'node',
      tsconfigRaw: { compilerOptions: { experimentalDecorators: true, useDefineForClassFields: false, target: 'es2024' } },
      loader: { '.css': 'empty', '.svg': 'empty', '.png': 'empty', '.html': 'empty' },
      plugins: [{
        name: 'registered',
        setup(build) {
          build.onResolve({ filter: /^registered:/ }, () => ({ path: 'places', namespace: 'registered' }));
          build.onLoad({ filter: /./, namespace: 'registered' }, () => ({ contents: watched }));
          build.onResolve({ filter: /^[^./]/ }, ({ path }) => /^(vs\/|registered:)/.test(path) || /^\w:/.test(path) ? undefined : { path, external: true });
          for (const [filter, ...pairs] of changes) build.onLoad({ filter }, ({ path }) => {
            let contents = readFileSync(path, 'utf8').replaceAll('\r\n', '\n');
            for (let i = 0; i < pairs.length; i += 2) {
              if (!contents.includes(pairs[i])) throw new Error(`${path} has changed`);
              contents = contents.replace(pairs[i], () => pairs[i + 1]);
            }
            return { contents: contents + note, loader: 'ts' };
          });
        },
      }],
    });
    // The bundle says where each file begins.
    const starts = [], files = [];
    readFileSync(outfile, 'utf8').split('\n').forEach((line, index) => {
      const file = /^\/\/ (\S+\.ts)$/.exec(line)?.[1];
      if (file) { starts.push(index + 1); files.push(file.replace(/^.*?\bvs\//, 'vs/')); }
    });
    const file = line => {
      let low = 0, high = starts.length;
      while (low < high) { const middle = low + high >> 1; if (starts[middle] <= line) low = middle + 1; else high = middle; }
      return files[low - 1];
    };
    const own = /contextkey\.ts$|keybindingsRegistry\.ts$|\/actions\.ts$|editorExtensions\.ts$/;
    const where = lines => { const all = lines.filter(Boolean).map(file).filter(Boolean); return all.find(path => !own.test(path)) ?? all[0]; };
    return Object.fromEntries(Object.entries(systems).map(([platform, name]) => {
      const answer = join(folder, platform + '.json');
      const { status, stderr } = spawnSync(process.execPath, ['--stack-trace-limit=40', join(import.meta.dirname, 'browserless.mjs'), platform, outfile, answer], { encoding: 'utf8' });
      if (process.env.CODE_GPUI_SHOW) console.log(stderr);
      if (status !== 0) throw new Error('VS Code did not load: ' + stderr);
      const all = JSON.parse(readFileSync(answer, 'utf8'));
      for (const list of [all.keys, all.menus, all.names]) for (const item of list) item.file = where(item.lines ?? []), delete item.lines;
      return [name, all];
    }));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** The manifests of the built-in extensions. */
export function manifests() {
  const folder = join(source, 'extensions');
  return readdirSync(folder).flatMap(name => {
    try {
      const read = file => JSON.parse(readFileSync(join(folder, name, file), 'utf8'));
      const manifest = read('package.json');
      let texts = {};
      try { texts = read('package.nls.json'); } catch {}
      const text = value => typeof value === 'string' ? value.replace(/^%(.*)%$/, (all, key) => texts[key]?.message ?? texts[key] ?? all) : value;
      return [{ name, contributes: manifest.contributes ?? {}, text }];
    } catch (error) {
      if (error.code === 'ENOENT' || error.code === 'ENOTDIR') return [];
      throw error;
    }
  });
}

if (process.argv[1] === import.meta.filename) writeFileSync(process.argv[2], JSON.stringify(await registered(), null, 1));

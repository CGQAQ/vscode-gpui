import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { declared } from '../protocol/declared.mjs';
import { project } from './helpers.mjs';

test('tells commands from buttons, views, editors and settings', t => {
  const { root } = project(t);
  const put = (path, text) => {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  put('workbench/contrib/files/browser/names.ts', `
export const VIEW_ID = 'workbench.explorer.sampleView';
export enum SampleId {
  Show = 'workbench.action.sample.show',
  Never = 'workbench.action.sample.never',
}
export const enum InlinedId {
  Hide = 'workbench.action.sample.hide',
  Limit = 'files.sampleInlined',
}
export const enum SortKey {
  Found = 'foundTime',
}
abstract class Sort extends Action2 {
  constructor(private sortKey: SortKey, title: string) {
    super({
      id: \`workbench.action.sample.sort.\${sortKey}\`,
      title,
    });
  }
}
class SortByTime extends Sort {
  constructor() { super(SortKey.Found, localize('sort', "Sort by Time")); }
}
class Base extends Action2 { }
class Shown extends Base {
  static readonly ID = 'workbench.action.sample.base';
  constructor() { super({ id: Shown.ID, title: 'Shown' }); }
}
class Related extends Base {
  constructor() { super({ openInPeek: false }, { id: 'workbench.action.sample.related', title: 'Related' }); }
}
class Retry extends Action {
  constructor() { super('workbench.files.action.sampleRetry', 'Retry'); }
}
registerAction2(Shown);
CommandsRegistry.registerCommand(SampleId.Show, () => { });
CommandsRegistry.registerCommand(InlinedId.Hide, () => { });
const input = { id: 'workbench.editors.sampleInput' };
registerViews([{
  id: VIEW_ID,
  name: 'Sample',
  ctorDescriptor: new SyncDescriptor(SampleView),
}]);
`);
  put('workbench/contrib/files/browser/files.contribution.ts', `
const sample = 'files.sampleLimit';
configurationRegistry.registerConfiguration({
  properties: {
    [sample]: {
      type: 'number',
    },
    [InlinedId.Limit]: {
      type: 'boolean',
    },
    'files.sampleGroup': {
      // How it works.
      markdownDescription: 'Text',
    },
    sampleGroup: {
      type: 'object',
    },
  }
});
`);
  const { commands, settings, others } = declared(root, /chat/);
  assert.deepEqual([...commands.keys()].sort(),
    ['workbench.action.sample.base', 'workbench.action.sample.hide', 'workbench.action.sample.related',
      'workbench.action.sample.show', 'workbench.action.sample.sort.foundTime', 'workbench.explorer.sampleView.focus']);
  assert.deepEqual([...settings.keys()].sort(), ['files.sampleGroup', 'files.sampleInlined', 'files.sampleLimit']);
  assert.deepEqual(Object.fromEntries([...others].map(([id, { kind }]) => [id, kind])), {
    'workbench.action.sample.never': 'unread', 'workbench.files.action.sampleRetry': 'button',
    'workbench.editors.sampleInput': 'editor', 'workbench.explorer.sampleView': 'view',
  });
});

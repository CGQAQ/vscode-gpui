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
export const enum SampleId {
  Show = 'workbench.action.sample.show',
  Never = 'workbench.action.sample.never',
}
class Base extends Action2 { }
class Shown extends Base {
  static readonly ID = 'workbench.action.sample.base';
  constructor() { super({ id: Shown.ID, title: 'Shown' }); }
}
class Retry extends Action {
  constructor() { super('workbench.files.action.sampleRetry', 'Retry'); }
}
registerAction2(Shown);
CommandsRegistry.registerCommand(SampleId.Show, () => { });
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
    ['workbench.action.sample.base', 'workbench.action.sample.show', 'workbench.explorer.sampleView.focus']);
  assert.deepEqual([...settings.keys()].sort(), ['files.sampleGroup', 'files.sampleLimit']);
  assert.deepEqual(Object.fromEntries([...others].map(([id, { kind }]) => [id, kind])), {
    'workbench.action.sample.never': 'unread', 'workbench.files.action.sampleRetry': 'button',
    'workbench.editors.sampleInput': 'editor', 'workbench.explorer.sampleView': 'view',
  });
});

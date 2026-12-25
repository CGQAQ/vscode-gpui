// The tabs of one group: where new ones open, and which one follows a closed one.
import { TestConfigurationService } from 'vs/platform/configuration/test/common/testConfigurationService.ts';
import { IConfigurationService } from 'vs/platform/configuration/common/configuration.ts';
import { InstantiationService } from 'vs/platform/instantiation/common/instantiationService.ts';
import { ServiceCollection } from 'vs/platform/instantiation/common/serviceCollection.ts';
import { EditorCloseContext, EditorsOrder } from 'vs/workbench/common/editor.ts';
import { EditorGroupModel } from 'vs/workbench/common/editor/editorGroupModel.ts';
import { EditorInput } from 'vs/workbench/common/editor/editorInput.ts';

const runs = Number(process.env.CONFORM_RUNS ?? 80), length = 14;
let seed = 7;
/** The same numbers each time. */
function any(count) {
  seed = (seed + 0x6D2B79F5) | 0;
  let next = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  next = (next + Math.imul(next ^ (next >>> 7), 61 | next)) ^ next;
  return ((next ^ (next >>> 14)) >>> 0) % count;
}

class Input extends EditorInput {
  constructor(name) { super(); this.name = name; }
  get typeId() { return 'test'; }
  get resource() { return undefined; }
  matches(other) { return other === this; }
}
const names = 'abcdefgh';
const steps = {
  open: (group, input) => group.openEditor(input, { pinned: true, active: true }),
  peek: (group, input) => group.openEditor(input, { pinned: false, active: true }),
  behind: (group, input) => group.openEditor(input, { pinned: true, active: false }),
  close: (group, input) => group.closeEditor(input, EditorCloseContext.UNKNOWN, true),
  keep: (group, input) => group.pin(input),
  pin: (group, input) => group.stick(input),
  unpin: (group, input) => group.unstick(input),
  move(group, input, to) {
    if (group.indexOf(input) === to) return;
    group.moveEditor(input, to);
    group.pin(input);
  },
};
const kinds = ['open', 'open', 'peek', 'peek', 'peek', 'behind', 'close', 'close', 'keep', 'pin', 'unpin', 'move'];

const cases = Array.from({ length: runs }, () => {
  const position = ['left', 'right', 'first', 'last'][any(4)], recent = any(4) > 0;
  const configuration = new TestConfigurationService({ workbench: { editor: { openPositioning: position, focusRecentEditorAfterClose: recent } } });
  const group = new InstantiationService(new ServiceCollection([IConfigurationService, configuration])).createInstance(EditorGroupModel, undefined);
  const inputs = new Map([...names].map(name => [name, new Input(name)]));
  const listed = order => group.getEditors(order).map(input => input.name).join('');
  return { position, recent, steps: Array.from({ length }, () => {
    const open = listed(EditorsOrder.SEQUENTIAL);
    const kind = open.length < 2 ? 'open' : kinds[any(kinds.length)];
    const from = ['open', 'peek'].includes(kind) ? names : kind === 'behind' ? [...names].filter(name => !open.includes(name)).join('') || names : open;
    const name = from[any(from.length)], to = kind === 'move' ? [any(open.length)] : [];
    steps[kind](group, inputs.get(name), ...to);
    // The tabs, the active one, the preview, how many are pinned, and the last used ones first.
    return [[kind, name, ...to].join(' '), [listed(EditorsOrder.SEQUENTIAL), group.activeEditor?.name ?? '-', group.previewEditor?.name ?? '-',
      group.stickyCount, listed(EditorsOrder.MOST_RECENTLY_ACTIVE)].join(' ')];
  }) };
});
process.stdout.write(JSON.stringify({ cases }), () => process.exit(0));

// The merge editor: which lines of two changed texts belong together, what the
// result starts with, and what the check boxes and the user make of it.
import { transaction } from 'vs/base/common/observable.ts';
import { DisposableStore } from 'vs/base/common/lifecycle.ts';
import { Range } from 'vs/editor/common/core/range.ts';
import { linesDiffComputers } from 'vs/editor/common/diff/linesDiffComputers.ts';
import { createModelServices, createTextModel } from 'vs/editor/test/common/testTextModel.ts';
import { NullTelemetryService } from 'vs/platform/telemetry/common/telemetryUtils.ts';
import { toLineRange, toRangeMapping } from 'vs/workbench/contrib/mergeEditor/browser/model/diffComputer.ts';
import { MergeEditorLineRange } from 'vs/workbench/contrib/mergeEditor/browser/model/lineRange.ts';
import { DetailedLineRangeMapping } from 'vs/workbench/contrib/mergeEditor/browser/model/mapping.ts';
import { MergeEditorModel } from 'vs/workbench/contrib/mergeEditor/browser/model/mergeEditorModel.ts';
import { ModifiedBaseRangeState } from 'vs/workbench/contrib/mergeEditor/browser/model/modifiedBaseRange.ts';
import { MergeEditorTelemetry } from 'vs/workbench/contrib/mergeEditor/browser/telemetry.ts';
import { dice, some } from './dice.mjs';

const kinds = ['base', 'one', 'two', 'both', 'other'];
const named = state => kinds[state.kind] + (state.kind === 3 ? ` ${state.firstInput}${state.smartCombination ? ' smart' : ''}` : '');
const lines = range => [range.startLineNumber - 1, range.endLineNumberExclusive - 1];
const settle = async model => {
  for (let round = 0; round < 50; round++) await new Promise(done => setImmediate(done));
  if (!model.isUpToDate.get()) throw Error('Still busy');
};

/** `open` is a file that is there already. A step is a place with a side that is clicked, a text by hand, or a command for all. */
async function run(given) {
  const { base, sides, open, legacy, steps = [] } = given, store = new DisposableStore();
  const services = createModelServices(store), text = value => store.add(createTextModel(value, 'plaintext'));
  const computer = legacy ? linesDiffComputers.getLegacy() : linesDiffComputers.getDefault();
  const compare = { async computeDiff(old, next) {
    const { changes } = computer.computeDiff(old.getLinesContent(), next.getLinesContent(), { ignoreTrimWhitespace: false, maxComputationTimeMs: 10000, computeMoves: false });
    return { diffs: changes.map(change => new DetailedLineRangeMapping(toLineRange(change.original), old, toLineRange(change.modified), next, change.innerChanges?.map(toRangeMapping).filter(Boolean))) };
  } };
  const [one, two] = sides.map(side => ({ textModel: text(side), title: '', description: '', detail: '' }));
  const result = text(open ?? base);
  const model = store.add(services.createInstance(MergeEditorModel, text(base), one, two, result, compare, { resetResult: open === undefined }, new MergeEditorTelemetry(NullTelemetryService)));
  await model.onInitialized;
  await settle(model);
  const places = model.modifiedBaseRanges.get();
  const blocks = places.map(place => [lines(place.baseRange), lines(place.input1Range), lines(place.input2Range), place.isEqualChange ? 'equal' : place.isConflicting ? 'conflict' : '',
    place.canBeCombined && place.isConflicting ? place.isOrderRelevant ? 'ordered' : 'combined' : ''].join(' ').trim());
  const states = () => places.map(place => named(model.getState(place).get()) + (model.isHandled(place).get() ? '' : ' open'));
  let last = result.getValue();
  const start = { text: last, states: states() }, found = [];
  for (const step of steps) {
    const set = (place, state) => transaction(tx => model.setState(place, state(model.getState(place).get()), true, tx));
    if (step.side) set(places[step.at], state => state.toggle(step.side));
    else if (step.dumb) set(places[step.at], () => ModifiedBaseRangeState.base.withInputValue(step.dumb, true).withInputValue(3 - step.dumb, true, false));
    else if (step.all) for (const place of places) set(place, state => state.withInputValue(step.all, true));
    else if (step.combined) {
      // As in "Accept All Combination".
      for (const place of places) {
        const state = model.getState(place).get();
        if (state.kind !== 4 && !state.isInputIncluded(1) && place.canBeCombined) set(place, state => state.withInputValue(1, true).withInputValue(2, true, true));
      }
    } else {
      // As in the constructor of MergeEditorViewModel.
      const [from, to, now] = step.type, range = new Range(from + 1, 1, to + 1, 1), old = model.translateResultRangeToBase(range);
      const near = model.findModifiedBaseRangesInRange(MergeEditorLineRange.fromLength(old.startLineNumber, old.endLineNumber - old.startLineNumber));
      result.pushEditOperations(null, [{ range, text: now }], () => null);
      if (near.length === 1) transaction(tx => model.setHandled(near[0], true, tx));
    }
    await settle(model);
    const now = result.getValue();
    found.push({ ...step, ...(now !== last && { text: now }), states: states() });
    last = now;
  }
  store.dispose();
  return { base, sides, ...(open !== undefined && { open }), ...(legacy && { legacy }), blocks, start, steps: found };
}

const words = ['one', 'two', 'red', 'blue', 'x', 'y1'], signs = [' = ', ', ', '(', '); '];
const known = [
  // From model.test.ts.
  { base: 'line1\nline2', sides: ['0\nline1\nline2', '0\nline1\nline2'], steps: [{ at: 0, side: 1 }, { at: 0, side: 2 }] },
  { base: '', sides: ['input1', 'input2'], steps: [{ at: 0, side: 1 }, { at: 0, side: 2 }] },
  { base: 'hello', sides: ['hallo', 'helloworld'], steps: [{ at: 0, side: 1 }, { at: 0, side: 2 }] },
  { base: 'Zürich\nBern\nBasel\nChur\nGenf\nThun', sides: ['Zürich\nBern\nChur\nDavos\nGenf\nThun\nfunction f(b:boolean) {}', 'Zürich\nBern\nBasel (FCB)\nChur\nGenf\nThun\nfunction f(a:number) {}'], steps: [{ at: 2, side: 1 }, { at: 2, side: 2 }] },
];

function* given() {
  yield* known;
  for (const seed of some('CONFORM_MERGE', '1,40')) {
    const roll = dice(seed * 15485863), pick = list => list[roll(list.length)];
    const line = () => roll(8) ? Array.from({ length: 1 + roll(3) }, () => pick(words) + pick(signs)).join('') : '';
    const change = text => {
      const all = text.slice();
      for (let count = 1 + roll(3); count > 0; count--) {
        const at = roll(all.length + 1), kind = roll(5);
        if (kind === 0) all.splice(at, 0, ...Array.from({ length: 1 + roll(2) }, line));
        else if (kind === 1) all.splice(at, 1 + roll(2));
        else if (at < all.length) all[at] = kind === 2 ? line() : all[at].replace(pick(words), pick(words)) + (roll(3) ? '' : ' end');
      }
      return all;
    };
    const base = Array.from({ length: 1 + roll(9) }, line);
    let [left, right] = [change(base), change(base)];
    if (roll(6) === 0) right = left;
    else if (roll(5) === 0) [left, right] = [change(left), change(left)];
    const item = { base: base.join('\n'), sides: [left.join('\n'), right.join('\n')] };
    if (item.sides.every(side => side === item.base)) continue;
    if (roll(4) === 0) item.legacy = true;
    if (roll(4) === 0) item.open = pick([left, right, change(base), change(left), [...left, ...right]]).join('\n');
    item.steps = Array.from({ length: roll(5) }, () => [roll(9), roll(7), roll(4), roll(3), line()]);
    yield item;
  }
}

(async () => {
  const cases = [];
  for (const item of given()) {
    // Steps need the number of places.
    const { blocks, start } = await run({ ...item, steps: [] });
    const size = start.text.split('\n').length;
    if (!blocks.length) continue;
    const steps = item.steps.map(step => {
      if (!Array.isArray(step)) return step;
      const [at, kind, from, count, now] = step;
      if (kind === 0) return from === 3 ? { combined: true } : { all: 1 + from % 2 };
      if (kind === 1) return { at: at % blocks.length, dumb: 1 + from % 2 };
      const line = Math.min(from, size - 1);
      return kind === 2 ? { type: [line, Math.min(line + count, size - 1), now + '\n'] } : { at: at % blocks.length, side: 1 + from % 2 };
    });
    cases.push(await run({ ...item, steps }).catch(error => { console.error(`Left out: ${JSON.stringify({ ...item, steps })}\n${error.message}`); }));
  }
  process.stdout.write(JSON.stringify({ cases: cases.filter(Boolean) }), () => process.exit());
})().catch(error => { console.error(error); process.exit(1); });

import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { test } from 'node:test';
import { marked } from '../src/text-marks.mjs';
import { launch, project } from './helpers.mjs';

const fixture = resolve('test/walkthroughs-fixture');
const id = 'fixture.walkthroughs#start';

test('descriptions have bold, slanted and code texts', () => {
  const read = text => marked(text).map(({ text, look }) => [text, look]);
  assert.deepEqual(read('A **short** tour with ``$(x)`` and __more__.'), [
    ['A ', undefined], ['short', 'bold'], [' tour with ', undefined], ['$(x)', 'code'], [' and ', undefined],
    ['more', 'italic'], ['.', undefined],
  ]);
  assert.deepEqual(read('2 ** 3 and a__b'), [['2 ** 3 and a__b', undefined]]);
  assert.deepEqual(read('``a ** b`` **c**'), [['a ** b', 'code'], [' ', undefined], ['c', 'bold']]);
  assert.deepEqual(read(''), []);
});

test('the window gets the walkthroughs that fit, and learns what completes them', async t => {
  const p = project(t);
  writeFileSync(join(p.root, 'a.tour'), '');
  const h = await launch(t, p, fixture);
  let { items } = await h.next('walkthroughs');
  if (!items[0].featured) ({ items } = await h.next('walkthroughs'));
  assert.equal(items.length, 1);
  const [tour] = items;
  assert.deepEqual([tour.id, tour.title, tour.source, tour.featured], [id, 'Take the Tour', 'Tour Guide', true]);
  assert.deepEqual(tour.steps.map(step => step.id.split('#')[2]), ['hello', 'ready', 'speed', 'outside']);
  const [hello, ready, speed, outside] = tour.steps;
  assert.deepEqual(hello.lines.map(line => line.button), [false, true, false]);
  assert.deepEqual(hello.lines[1].nodes[0].parts.map(part => part.iconId ?? part.text), ['megaphone', ' Say Hello']);
  assert.deepEqual(hello.events, ['onCommand:tour.hello']);
  assert.equal(basename(hello.media.files.dark), 'hello.svg');
  assert.deepEqual([ready.events, ready.met, ready.media.type], [[], false, 'markdown']);
  assert.deepEqual(speed.events, ['onSettingChanged:tour.speed', 'onCommand:tour.hello']);
  assert.deepEqual([speed.media.files.dark, speed.media.files.light].map(path => basename(path)), ['dark.png', 'light.png']);
  assert.deepEqual([outside.events, outside.media.files, outside.media.alt],
    [['stepSelected:' + id + '#outside'], undefined, 'Not there']);

  h.send({ type: 'walkthroughOpened', id });
  h.send({ type: 'welcomeLink', href: hello.lines[1].nodes[0].href });
  assert.equal((await h.next('walkthroughProgress')).event, 'onCommand:tour.hello');
  h.command('tour.ready');
  const after = (await h.next('walkthroughs')).items[0];
  assert.equal(after.steps[1].met, true);
  assert.deepEqual([after.steps[4].title, after.steps[4].media.files], ['Only when ready', undefined]);

  // A view completes a step when it comes to the screen.
  h.send({ type: 'panelFocus', tree: ['tour.places'] });
  assert.equal((await h.next('walkthroughProgress')).event, 'onView:tour.places');

  h.command('tour.open');
  const request = await h.next('nativeCommand');
  assert.equal(request.id, 'workbench.action.openWalkthrough');
  assert.deepEqual(request.arg, { walkthrough: { category: id, step: 'speed' }, options: true });
  h.result(request, { ok: true });
  await h.stop();
});

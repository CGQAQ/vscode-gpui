import assert from 'node:assert/strict';
import test from 'node:test';
import { launch, project } from './helpers.mjs';

async function open(t, id = 'grove.list') {
  const h = await launch(t, project(t), 'test/tree-state-fixture');
  const status = {};
  while (Object.keys(status).length < 3) {
    const { id: entry, ...rest } = await h.next('status');
    status[entry] = rest;
  }
  if (!id) return { h, status };
  let shown = [];
  const until = async filter => {
    while (!shown.length || !filter(shown)) shown = (await h.next('tree')).tree.rows;
    return shown;
  };
  h.command(id + '.focus');
  h.send({ type: 'panelFocus', tree: [id] });
  const rows = await until(rows => rows.length > 3);
  const act = (label, action, more) => {
    const { handle } = shown.find(row => row.label === label);
    h.send({ type: 'treeAction', id, action, handle, ...more });
  };
  const run = async name => {
    h.command('grove.' + name);
    return h.message();
  };
  const labels = () => shown.map(row => '  '.repeat(row.depth) + row.label);
  return { h, status, rows, until, act, run, labels };
}

const tipOf = async (h, at) => {
  h.send({ type: 'tip', request: 5, ...at });
  const { request, text } = await h.next('tip');
  assert.equal(request, 5);
  return text;
};

test('only new and changed rows are asked for', async t => {
  const { h, until, act, run, labels } = await open(t);
  assert.deepEqual(labels(), ['oak', '  acorn', '  leaf', 'pine', 'note', 'tree.js', 'quiet']);
  assert.deepEqual(await run('asked'), ['top', 'oak']);
  act('pine', 'toggle');
  await until(rows => rows.length === 9);
  act('pine', 'toggle');
  await until(rows => rows.length === 7);
  act('pine', 'toggle');
  await until(rows => rows.length === 9);
  assert.deepEqual(await run('asked'), ['pine']);
  // A changed row asks for its own children, and the others stay.
  h.command('grove.rename');
  await until(rows => rows.some(row => row.label === 'fir'));
  assert.deepEqual(await run('asked'), ['pine']);
  // Nobody sees the view, so nothing is asked for until it is there again.
  h.send({ type: 'panelFocus' });
  h.command('grove.all');
  assert.deepEqual(await run('asked'), []);
  h.send({ type: 'panelFocus', tree: ['grove.list'] });
  await h.next('tree');
  assert.deepEqual((await run('asked')).sort(), ['oak', 'pine', 'top']);
  await h.stop();
});

test('a row opens for a drag that waits above it, and nothing gets selected', async t => {
  const { h, until, act, run } = await open(t);
  act('pine', 'unfold');
  await until(rows => rows.length === 9);
  assert.deepEqual(await run('seen'), ['open pine']);
  // An open row stays open, and one without others below it is left alone.
  act('pine', 'unfold');
  act('note', 'unfold');
  act('note', 'open');
  await h.next('tree');
  assert.deepEqual(await run('seen'), ['select note']);
  await h.stop();
});

test('an error of a provider is a message, and the view is empty', async t => {
  const { h, until, run } = await open(t);
  h.command('grove.fail');
  assert.equal((await h.next('error')).text, 'The grove is closed');
  for (;;) if ((await h.next('tree')).tree.empty) break;
  h.command('grove.heal');
  await until(rows => rows.length === 7);
  h.command('grove.unknown');
  assert.equal((await h.next('error')).text, 'No view is registered with id: grove.nowhere');
  await run('seen');
});

test('boxes of a tree follow each other', async t => {
  const { h, rows, until, act, run } = await open(t);
  assert.deepEqual(rows.map(row => row.checked), [false, false, false, undefined, undefined, undefined, undefined]);
  assert.equal(rows[0].boxTip, 'Take the oak');
  act('oak', 'check');
  await until(rows => rows[2].checked);
  assert.deepEqual(await run('seen'), ['box oak1,acorn1,leaf1']);
  act('leaf', 'check');
  const now = await until(rows => !rows[2].checked);
  assert.deepEqual(now.slice(0, 3).map(row => row.checked), [false, true, false]);
  assert.deepEqual(await run('seen'), ['box leaf0,oak0']);
  act('leaf', 'check');
  await until(rows => rows[0].checked);
  assert.deepEqual(await run('seen'), ['box leaf1,oak1']);
  await h.stop();
});

test('texts beside, above and below the rows', async t => {
  const { h, rows, run } = await open(t);
  const [, , , pine, note, file, quiet] = rows;
  assert.deepEqual([pine.asks, note.asks, file.asks, quiet.asks], [true, true, true, undefined]);
  assert.deepEqual([pine.tooltip, quiet.tooltip, file.description], [undefined, '', 'src']);
  const at = row => ({ of: 'tree', id: 'grove.list', handle: row.handle });
  const text = await tipOf(h, at(note));
  assert.deepEqual(text, { value: '![](icon:info/ea74) A **note** with a [command](command:grove.asked)', commands: true });
  assert.equal((await tipOf(h, at(pine))).value, 'Found ![](icon:check/eab2) late');
  await tipOf(h, at(pine));
  // An item is only looked up once, and a file without a tooltip has its path.
  assert.match((await tipOf(h, at(file))).value, /src.*tree\.js$/);
  assert.deepEqual((await run('asked')).filter(name => name.startsWith('resolve')), ['resolve note', 'resolve pine', 'resolve file']);
  const message = async name => {
    h.command('grove.' + name);
    return (await h.next('tree')).tree.message;
  };
  const parts = await message('message');
  assert.deepEqual(parts.map(part => Object.keys(part)[0]), ['text', 'button', 'text']);
  assert.equal(parts[1].button.nodes[0].href, 'command:grove.asked');
  assert.equal(parts[2].text.value, 'See ![](icon:book/eaa4) [more](https://example.com)');
  assert.deepEqual(await message('plain'), [{ plain: 'Only *text*' }]);
  assert.equal(await message('quiet'), undefined);
  await h.stop();
});

test('an extension brings its rows into view', async t => {
  const { h, until, run, labels } = await open(t);
  h.command('grove.reveal');
  await until(rows => rows.length === 11);
  assert.deepEqual(labels().slice(3, 9), ['pine', '  cone', '  branch', '    needle', '    twig', 'note']);
  // Rows that the extension opens are told like others.
  assert.deepEqual(await run('seen'), ['open pine', 'open branch']);
  h.command('grove.deep');
  await until(rows => rows.some(row => row.label === 'bud'));
  assert.deepEqual((await run('seen')).sort(), ['open twig', 'select bud']);
  await h.stop();
});

test('progress is at the view that it belongs to', async t => {
  const { h, run } = await open(t);
  const place = async name => {
    h.command('grove.' + name);
    for (;;) {
      const event = await h.next('progress');
      if (event.title !== 'Loading...') return [event.title, event.place, event.view, event.done];
    }
  };
  assert.deepEqual(await place('work'), ['Growing', 'view', 'grove.list', false]);
  assert.deepEqual(await place('done'), ['Growing', 'view', 'grove.list', true]);
  assert.deepEqual(await place('git'), ['Counting', 'view', 'workbench.view.scm', false]);
  assert.deepEqual(await place('done'), ['Counting', 'view', 'workbench.view.scm', true]);
  await run('seen');
  await h.stop();
});

test('entries of the status bar', async t => {
  const { h, status } = await open(t, null);
  const byText = text => Object.entries(status).find(([, entry]) => entry.text === text);
  const [season, summer] = byText('Summer');
  assert.deepEqual([summer.left, summer.priority, summer.tooltip, summer.command], [true, 7, 'The season', 'grove.asked']);
  assert.equal(summer.spoken, 'sun  Summer, The season');
  const [lazy, { asks, tooltip }] = byText('Lazy');
  assert.deepEqual([asks, tooltip], [true, undefined]);
  assert.equal((await tipOf(h, { of: 'status', id: lazy })).value, 'Asked ![](icon:beaker/ea79)');
  h.command('grove.asked');
  assert.deepEqual(await h.message(), ['tip']);
  const { commands } = await tipOf(h, { of: 'status', id: byText('Noted')[0] });
  assert.deepEqual(commands, ['grove.asked']);
  assert.equal(await tipOf(h, { of: 'status', id: 'gone' }), undefined);
  // What it says before it runs is also the entry that it makes later.
  h.command('grove.winter');
  assert.deepEqual(await h.message(), ['Season', 1, 7]);
  const changed = await h.next('status');
  assert.deepEqual([changed.id, changed.text, changed.left], [season, 'Winter', true]);
  await h.stop(/.*/s);
});

test('rows of a list have tooltips', async t => {
  const { h } = await open(t, null);
  h.command('grove.pick');
  const pick = await h.next('pick');
  assert.deepEqual(pick.items.map(({ asks, tooltip }) => [asks, tooltip]), [[true, undefined], [undefined, 'Second']]);
  const { session } = pick.options.live;
  assert.equal((await tipOf(h, { of: 'pick', session, handle: pick.items[0].handle })).value, 'The **first**');
  h.result(pick, undefined, false);
  await h.stop(/.*/s);
});

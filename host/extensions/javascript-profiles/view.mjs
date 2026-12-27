// The page of a profile.
import { barsOf } from './model.mjs';
import { bottomUp, bytes, chosen, isFile, measure, percent, shortPlace, topDown } from './rows.mjs';
import { make, Table } from './table.mjs';
import { Chart } from './chart.mjs';

const host = acquireVsCodeApi(), state = host.getState() ?? {}, page = document.querySelector('main');
const keep = change => host.setState(Object.assign(state, change));
const count = number => number.toLocaleString('en');

let asked = 0;
const waiting = new Map();

/** Asks the extension for rows, which it reads from the file. */
function ask(what, of, from) {
  return new Promise(done => {
    waiting.set(++asked, done);
    host.postMessage({ type: 'rows', request: asked, what, of, from });
  });
}

function tabs(list, now, choose) {
  const buttons = list.map(([name, title]) => make('button', { type: 'button', role: 'tab', 'aria-selected': String(name === now), tabindex: name === now ? '0' : '-1', 'data-name': name,
    click: () => pick(name), keydown: ({ key }) => {
      const at = list.findIndex(([other]) => other === name) + (key === 'ArrowRight' ? 1 : key === 'ArrowLeft' ? -1 : 0), next = buttons[at];
      if (next && next.dataset.name !== name) {
        next.focus();
        pick(next.dataset.name);
      }
    } }, title));
  const pick = name => {
    for (const button of buttons) {
      const on = button.dataset.name === name;
      button.setAttribute('aria-selected', String(on));
      button.tabIndex = on ? 0 : -1;
    }
    choose(name);
  };
  return make('div', { class: 'tabs', role: 'tablist' }, ...buttons);
}

function filterBox(label, changed) {
  let timer;
  const box = make('input', { type: 'text', placeholder: label, 'aria-label': label, spellcheck: 'false', input: () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      keep({ filter: box.value });
      changed(box.value);
    }, 120);
  } });
  box.value = state.filter ?? '';
  return box;
}

function showProfile(model) {
  const say = measure(model.unit), timed = model.unit === 'time', what = timed ? 'Time' : 'Size';
  const send = (fn, event) => host.postMessage({ type: 'open', fn, beside: Boolean(event?.altKey || event?.ctrlKey || event?.metaKey) });
  const number = (title, key) => ({ title, kind: 'measure', value: row => row[key], text: row => say(row[key]), part: row => model.all ? row[key] / model.all : 0, note: row => percent(row[key], model.all) });
  const table = new Table({
    label: 'Functions', sort: state.sort ?? { by: 0, down: true }, sorted: sort => keep({ sort }),
    columns: [number(`Self ${what}`, 'self'), number(`Total ${what}`, 'total'), { title: 'Function', kind: 'tree', words: true, value: row => row.name, text: row => row.name },
      { title: 'File', kind: 'file', words: true, value: row => shortPlace(model.functions[row.fn].place, model.root), text: row => shortPlace(model.functions[row.fn].place, model.root) }],
    link: row => isFile(model.functions[row.fn].place), open: (row, event) => send(row.fn, event),
  });
  const chart = new Chart({ model, bars: barsOf(model), measure: say, label: timed ? 'Flame chart' : 'Flame graph',
    open: (node, event) => isFile(model.functions[model.fn[node]].place) && send(model.fn[node], event),
    tell: (node, [from, to]) => {
      const { name, place } = model.functions[model.fn[node]];
      return [name, ...place ? [shortPlace(place, model.root)] : [], model.samples ? `${say(to - from)} from ${say(from)} on` : `${say(model.total[node])} in total, ${percent(model.total[node], model.all)}`,
        `${say(model.self[node])} by itself${model.samples ? ' in all calls from here' : ''}`];
    } });
  const none = make('p', { class: 'none', hidden: true }, 'No function has this name.');
  const room = make('div', { class: 'content' });
  const show = kept => {
    const filter = state.filter ?? '', isChart = state.tab === 'chart';
    room.replaceChildren(isChart ? chart.element : table.element, none);
    if (!state.sort) table.start(state.tab === 'down' ? 1 : 0);
    if (isChart) chart.find(chosen(model, filter));
    else table.fill((state.tab === 'down' ? topDown : bottomUp)(model, filter), kept);
    none.hidden = isChart || table.rows.length > 0;
    document.body.dataset.shows = state.tab;
  };
  state.tab ??= 'up';
  const total = make('span', { class: 'total' }, timed ? `${say(model.all)}${model.samples ? `, ${count(model.samples.length)} samples` : ''}` : `${say(model.all)} in samples`);
  page.replaceChildren(make('div', { class: 'tools' }, filterBox('Filter functions or files', () => show(true)),
    tabs([['up', 'Bottom-Up'], ['down', 'Top-Down'], ['chart', timed ? 'Flame Chart' : 'Flame Graph']], state.tab, tab => {
      keep({ tab });
      show();
    }), total), room);
  show();
  return { table, chart };
}

function showSnapshot({ classes, all, count: objects }) {
  const row = ({ node, label, name, id, size, kept, more, held, dim }) => ({ node, name, label, id, size, kept, dim,
    key: `${node}:${label ?? ''}`, more: state.held ? held : more, ask: () => rows(state.held ? 'holders' : 'content', node) });
  const rows = async (what, of, from = 0) => {
    const { rows: list, rest } = await ask(what, of, from), made = list.map(row);
    if (rest) made.push({ key: 'rest', name: `${count(rest)} more`, rest: () => rows(what, of, from + list.length) });
    return made;
  };
  const number = (title, key) => ({ title, kind: 'measure', value: row => row[key], text: row => bytes(row[key]), part: row => all ? row[key] / all : 0, note: row => percent(row[key], all) });
  const table = new Table({
    label: 'Objects', sort: state.sort ?? { by: 3, down: true }, sorted: sort => keep({ sort }),
    columns: [{ title: 'Object', kind: 'tree wide', words: true, value: row => row.name, text: row => row.node === undefined ? row.name
      : [...row.label === undefined ? [] : [make('span', { class: row.dim ? 'label dim' : 'label' }, row.label), state.held ? ' in ' : ': '], make('span', { class: 'object', title: row.name }, row.name), make('span', { class: 'id' }, ` @${row.id}`)] },
    { title: 'Count', kind: 'count', value: row => row.count ?? 0, text: row => row.count === undefined ? '' : count(row.count) }, number('Shallow Size', 'size'), number('Retained Size', 'kept')],
  });
  const none = make('p', { class: 'none', hidden: true }, 'No class has this name.');
  const show = kept => {
    const text = (state.filter ?? '').trim().toLowerCase();
    table.fill(classes.filter(({ name }) => name.toLowerCase().includes(text)).map(({ id, ...row }) => ({ ...row, key: id, more: true, ask: () => rows('objects', id) })), kept);
    none.hidden = table.rows.length > 0;
    document.body.dataset.shows = 'objects';
  };
  const choice = make('select', { 'aria-label': 'What the rows of an object show', change: () => {
    keep({ held: choice.value === 'held' });
    show();
  } }, make('option', { value: 'content' }, 'Objects show what they hold'), make('option', { value: 'held' }, 'Objects show what holds them'));
  choice.value = state.held ? 'held' : 'content';
  page.replaceChildren(make('div', { class: 'tools' }, filterBox('Filter classes', () => show(true)), choice, make('span', { class: 'total' }, `${bytes(all)}, ${count(objects)} objects`)), make('div', { class: 'content' }, table.element, none));
  show();
  return { table };
}

addEventListener('message', ({ data }) => {
  if (data.type === 'rows') {
    waiting.get(data.request)?.(data);
    waiting.delete(data.request);
  } else if (data.type === 'profile') showProfile(data.model);
  else if (data.type === 'snapshot') showSnapshot(data.model);
  else if (data.type === 'error') page.replaceChildren(make('p', { class: 'none', role: 'alert' }, data.message));
});
host.postMessage({ type: 'ready' });

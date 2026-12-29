// The lists of tasks, as in `taskQuickPick.ts` of Code - OSS. The first has
// what ran last, the tasks of the files, and a row for each kind of task that
// extensions know. Only a kind that somebody chooses starts its extension.
import { URI } from 'vs/base/common/uri.js';
import { say } from '../words.mjs';
import { isPlain, isSame, trace } from './recent.mjs';

const ALL = say('Show All Tasks...'), BACK = say('Go back ↩');
const gear = { icon: 'gear', tooltip: say('Configure Task') };
const remove = { icon: 'close', tooltip: say('Remove Recently Used Task') };
const pin = { icon: 'pin', tooltip: say('Pin command') }, pinned = { icon: 'pinned', tooltip: say('Pinned command') };

const isRow = row => row.separator === undefined;

/** The rows with a button to pin them, and copies of the pinned ones above them. */
export function withPins(rows, recent, typed) {
  const add = (row, button) => ({ ...row, buttons: [button, ...row.buttons ?? []] });
  const top = typed ? [] : recent.pinned(rows.filter(isRow));
  return [...top.length ? [{ separator: 'pinned' }] : [], ...top.map(row => add(row, pinned)),
    ...rows.map(row => isRow(row) ? add(row, pin) : row)];
}

/** One list on the screen. Its rows change, and `choice()` is the next one that somebody takes, or nothing once it has gone. */
function openList(ui, placeholder, value, { pressed, typed = () => {} }) {
  let input, rows = [], isOver = false, answer = () => {};
  const over = row => {
    isOver = true;
    answer(row);
  };
  const on = {
    $onDidHide: () => {
      input.close();
      over();
    },
    $onDidAccept() {
      const { activeItems: [active], selectedItems: [chosen = active] } = input.state;
      answer(rows[chosen]);
    },
    $onDidTriggerItemButton: (_, item, button) => pressed(rows[item], rows[item].buttons[button]),
    $onDidChangeValue: (_, text) => typed(text),
  };
  const entry = ({ separator, icon, label, description, detail, alwaysShow, buttons = [] }, handle) => separator !== undefined
    ? { type: 'separator', label: separator }
    : { handle, label, description, detail, alwaysShow, iconPathDto: icon,
      buttons: buttons.map(({ icon, tooltip }, handle) => ({ handle, tooltip, iconPathDto: { id: icon } })) };
  return {
    show(list, changes) {
      rows = list;
      const properties = { items: rows.map(entry), busy: false, ...changes };
      if (input) input.set(properties);
      else input = ui.open({ type: 'quickPick', placeholder, value, matchOnDescription: true, ...properties }, on);
    },
    wait: () => input.set({ busy: true }),
    choice: () => isOver ? undefined : new Promise(resolve => { answer = resolve; }),
    close() {
      if (input?.close()) over();
    },
  };
}

/**
 * `configured` are the tasks of the files, without a start of an extension, and
 * `fetch` all of a kind. A chosen row has a `task`, which is null to configure
 * one, or the `trace` of one that ran before.
 */
export function createTaskPicker({ ui, recent, setting, limit, kinds, configured, fetch, isOwn, labelOf, describe, compare, configure, enable }) {
  const detailOf = ({ detail }) => setting('task.quickOpen.detail') ? detail : undefined;
  const skips = () => setting('task.quickOpen.skip') === true;
  const traceOf = task => trace(task, labelOf(task));
  const iconOf = ({ icon }) => icon && { id: icon.id || 'tools', color: icon.color ? { id: icon.color } : undefined };
  const rowOf = task => ({ task, label: labelOf(task), description: describe(task), detail: detailOf(task) });

  const placed = ({ scope }) => ({ scope: typeof scope === 'string' ? URI.parse(scope) : scope });

  /** What an extension can turn on to find its tasks. */
  function offer(kind) {
    if (setting(kind + '.autoDetect') !== 'off') return [];
    const label = say`${kind[0].toUpperCase() + kind.slice(1)} task detection is turned off. Enable ${kind} task detection...`;
    return [{ label, icon: { id: 'gear' }, enables: kind, alwaysShow: true }];
  }

  async function first(fallback) {
    const own = await configured(), known = recent.list(limit()).map(trace => ({ trace }));
    const rest = own.filter(task => {
      const same = known.find(item => isSame(item.trace, traceOf(task)));
      if (same) same.task = task;
      return !same;
    }).sort(compare);
    const past = known.filter(({ trace, task }) => task ? !task.hidden : !isPlain(trace.type));
    const rows = [];
    const group = (name, list) => { if (list.length) rows.push({ separator: name }, ...list); };
    group(say('recently used'), past.map(({ trace, task }) => ({ trace, ...task ? { ...rowOf(task), icon: iconOf(task) }
      : { label: trace.label, description: describe({ source: placed(trace) }), detail: detailOf(trace), icon: iconOf(trace) }, buttons: [gear, remove] })));
    group('configured', own.length ? rest.filter(task => !task.hidden).map(task => ({ ...rowOf(task), icon: iconOf(task), buttons: [gear] }))
      : [fallback]);
    const types = kinds();
    if (types.length) group('contributed', [...types.map(kind => ({ kind, label: kind, icon: { id: 'folder' } })),
      { kind: ALL, label: ALL, alwaysShow: true }]);
    return { rows, only: own.length === 1 ? own[0] : undefined };
  }

  async function second(kind) {
    const tasks = (await fetch(kind === ALL ? undefined : { type: kind })).sort(compare)
      .map(task => ({ ...rowOf(task), icon: iconOf(task), buttons: [gear] }));
    if (kind === ALL) return [...tasks, ...['grunt', 'gulp', 'jake'].flatMap(offer)];
    const back = { back: true, label: tasks.length ? BACK : `No ${kind} tasks found. ` + BACK, alwaysShow: true };
    return [...tasks, ...tasks.length ? [{ separator: '' }] : [], back, ...offer(kind)];
  }

  async function pick({ placeholder, fallback, type, name = '' }) {
    let level = type, text = name, rows, top;
    if (!level) {
      top = await first(fallback);
      if (top.only && skips()) return { task: top.only };
    }
    const draw = changes => list.show(level ? rows : withPins(top.rows, recent, text), changes);
    const list = openList(ui, placeholder, text, {
      typed(value) {
        const turns = !value !== !text;
        text = value;
        if (turns && !level && recent.pinned(top.rows.filter(isRow)).length) draw();
      },
      pressed(row, button) {
        if (button === gear) {
          list.close();
          configure(row);
        } else if (button === remove) {
          recent.remove(row.trace);
          top.rows = top.rows.filter(({ trace }) => !trace || trace !== row.trace);
          draw();
        } else {
          recent.pin(row, button === pin);
          draw();
        }
      },
    });
    let row;
    try {
      if (level) rows = await second(level);
      draw();
      for (;;) {
        row = await list.choice();
        if (!row || row.task !== undefined || row.trace) return row;
        if (row.enables) break;
        if (row.back) {
          level = undefined;
          top ??= await first(fallback);
          text = '';
          draw({ value: '' });
        } else {
          list.wait();
          rows = await second(row.kind);
          level = row.kind;
          if (level !== ALL) text = '';
          draw(level === ALL ? {} : { value: '' });
        }
      }
    } finally {
      list.close();
    }
    return await enable(row.enables) ? pick({ placeholder, fallback, type: row.enables }) : undefined;
  }

  /** The slower list with everything at once, also for the tasks of a group. */
  async function pickFrom(tasks, { placeholder, fallback, name = '' }) {
    const rows = [];
    if (tasks.length === 1) rows.push(rowOf(tasks[0]));
    else {
      const past = recent.list(limit()).flatMap(known => tasks.find(task => isSame(known, traceOf(task))) ?? []);
      const others = tasks.filter(task => !past.includes(task)).sort(compare);
      const group = (name, list) => {
        if (list.length) rows.push({ separator: name }, ...list.map(task => ({ ...rowOf(task), buttons: [gear] })));
      };
      group(say('recently used tasks'), past);
      group(say('configured tasks'), others.filter(isOwn));
      group(say('detected tasks'), others.filter(task => !isOwn(task)));
    }
    if (rows.length === 1 && skips()) return rows[0];
    if (!rows.length) rows.push(fallback);
    const list = openList(ui, placeholder, name, { pressed(row) {
      list.close();
      configure(row);
    } });
    list.show(rows);
    const row = await list.choice();
    list.close();
    return row;
  }

  return { pick, pickFrom };
}

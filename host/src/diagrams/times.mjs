// Diagrams along a line: Gantt charts, journeys, timelines and the commits of Git.
import { faint, on } from './colors.mjs';
import { Mistake } from './source.mjs';
import { Bounds, path, tag } from './svg.mjs';
import { wrong } from './charts.mjs';

const DAY = 86_400_000;
const UNITS = { ms: 1, s: 1000, m: 60_000, h: 3_600_000, d: DAY, w: 7 * DAY };
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

/** Read a date in a form such as `YYYY-MM-DD`. All times are without a zone. */
export function date(text, form) {
  if (form === 'X' || form === 'x') return /^-?\d+(\.\d+)?$/.test(text) ? Number(text) * (form === 'X' ? 1000 : 1) : null;
  const names = [];
  const pattern = form.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/YYYY|YY|MMMM|MMM|MM|M|DD|Do|D|HH|H|hh|h|mm|m|ss|s|SSS|A|a/g, name => {
    names.push(name);
    return { YYYY: '(\\d{4})', MMMM: '([A-Za-z]+)', MMM: '([A-Za-z]{3})', SSS: '(\\d{1,3})', A: '(AM|PM|am|pm)', a: '(AM|PM|am|pm)', Do: '(\\d{1,2})(?:st|nd|rd|th)' }[name] ?? '(\\d{1,2})';
  });
  const found = new RegExp(`^${pattern}$`).exec(text.trim());
  const part = { year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0, ms: 0 };
  if (!found) {
    const iso = /^(\d{4})-(\d\d?)-(\d\d?)(?:[T ](\d\d?):(\d\d)(?::(\d\d))?)?/.exec(text);
    return iso ? Date.UTC(iso[1], iso[2] - 1, iso[3], iso[4] ?? 0, iso[5] ?? 0, iso[6] ?? 0) : null;
  }
  let late = null;
  names.forEach((name, ix) => {
    const value = found[ix + 1];
    if (name === 'YYYY') part.year = Number(value);
    else if (name === 'YY') part.year = 2000 + Number(value);
    else if (name.startsWith('MMM')) part.month = MONTHS.findIndex(month => month.toLowerCase().startsWith(value.toLowerCase())) + 1;
    else if (/^M/.test(name)) part.month = Number(value);
    else if (/^D/.test(name)) part.day = Number(value);
    else if (/^[Hh]/.test(name)) part.hour = Number(value);
    else if (/^m/.test(name)) part.minute = Number(value);
    else if (/^s/.test(name)) part.second = Number(value);
    else if (name === 'SSS') part.ms = Number(value);
    else late = /p/i.test(value);
  });
  if (late !== null) part.hour = part.hour % 12 + (late ? 12 : 0);
  const time = Date.UTC(part.year, part.month - 1, part.day, part.hour, part.minute, part.second, part.ms);
  return Number.isFinite(time) ? time : null;
}

/** Write a date in the form of `strftime`. */
export function stamp(time, form) {
  const when = new Date(time), two = value => String(value).padStart(2, '0');
  const week = start => Math.floor((Math.floor((Date.UTC(when.getUTCFullYear(), when.getUTCMonth(), when.getUTCDate()) - Date.UTC(when.getUTCFullYear(), 0, 1)) / DAY) + 7 - (when.getUTCDay() - start + 7) % 7) / 7);
  const all = {
    Y: () => when.getUTCFullYear(), y: () => two(when.getUTCFullYear() % 100), m: () => two(when.getUTCMonth() + 1), d: () => two(when.getUTCDate()), e: () => String(when.getUTCDate()).padStart(2),
    B: () => MONTHS[when.getUTCMonth()], b: () => MONTHS[when.getUTCMonth()].slice(0, 3), A: () => DAYS[when.getUTCDay()], a: () => DAYS[when.getUTCDay()].slice(0, 3),
    H: () => two(when.getUTCHours()), I: () => two(when.getUTCHours() % 12 || 12), M: () => two(when.getUTCMinutes()), S: () => two(when.getUTCSeconds()), L: () => String(when.getUTCMilliseconds()).padStart(3, '0'),
    p: () => when.getUTCHours() < 12 ? 'AM' : 'PM', w: () => when.getUTCDay(), u: () => when.getUTCDay() || 7, U: () => two(week(0)), W: () => two(week(1)), V: () => two(week(1)), q: () => Math.floor(when.getUTCMonth() / 3) + 1,
    j: () => String(Math.floor((time - Date.UTC(when.getUTCFullYear(), 0, 1)) / DAY) + 1).padStart(3, '0'), x: () => `${when.getUTCMonth() + 1}/${when.getUTCDate()}/${when.getUTCFullYear()}`, X: () => stamp(time, '%H:%M:%S'), '%': () => '%',
  };
  return form.replace(/%-?([a-zA-Z%])/g, (text, name) => { const value = all[name]?.(); return value === undefined ? text : text[1] === '-' ? String(value).replace(/^[0 ]+(?=\d)/, '') : value; });
}

const STEPS = [[1, 'ms'], [10, 'ms'], [100, 'ms'], [1, 's'], [5, 's'], [15, 's'], [30, 's'], [1, 'm'], [5, 'm'], [15, 'm'], [30, 'm'], [1, 'h'], [3, 'h'], [6, 'h'], [12, 'h'], [1, 'd'], [2, 'd'], [1, 'w'], [2, 'w'], [1, 'month'], [3, 'month'], [6, 'month'], [12, 'month'], [60, 'month'], [120, 'month']];

function times(from, to, count, wanted, first) {
  const long = ([number, unit]) => number * (UNITS[unit] ?? 30.4 * DAY);
  const [number, unit] = wanted ?? STEPS.find(step => (to - from) / long(step) <= count) ?? STEPS.at(-1);
  const all = [];
  if (unit === 'month') {
    const start = new Date(from);
    for (let month = Math.ceil((start.getUTCFullYear() * 12 + start.getUTCMonth()) / number) * number; all.length < 400; month += number) {
      const time = Date.UTC(Math.floor(month / 12), month % 12, 1);
      if (time > to) break;
      if (time >= from) all.push(time);
    }
    return all;
  }
  const step = number * UNITS[unit];
  // Weeks begin on the day that the chart names. The first of January in 1970 was a Thursday.
  const shift = unit === 'w' ? ((first - 4 + 7) % 7) * DAY : 0;
  for (let time = Math.ceil((from - shift) / step) * step + shift; time <= to && all.length < 400; time += step) all.push(time);
  return all;
}

export function gantt(source, { words, colors, settings, now = Date.now() }) {
  const tasks = [], sections = [];
  let form = 'YYYY-MM-DD', axis = null, step = null, section = null, today = true, whole = false, first = 0;
  const off = new Set(), work = new Set();
  let weekend = [6, 0];
  const free = time => {
    const day = new Date(time).getUTCDay(), text = stamp(time, '%Y-%m-%d');
    if (work.has(text)) return false;
    return off.has(text) || off.has(DAYS[day].toLowerCase()) || (off.has('weekends') && weekend.includes(day));
  };
  const lasts = text => { const [, number, unit] = /^(\d+(?:\.\d+)?)\s*(ms|[smhdwMy])$/.exec(text) ?? []; return number ? [Number(number), unit] : null; };
  const after = (time, [number, unit]) => {
    if (unit !== 'M' && unit !== 'y') return time + number * UNITS[unit];
    const when = new Date(time);
    when.setUTCMonth(when.getUTCMonth() + number * (unit === 'y' ? 12 : 1));
    return when.getTime();
  };
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^dateFormat\s+(.*)$/.exec(line))) form = found[1].trim();
    else if ((found = /^axisFormat\s+(.*)$/.exec(line))) axis = found[1].trim();
    else if ((found = /^tickInterval\s+(\d+)\s*(millisecond|second|minute|hour|day|week|month)s?$/.exec(line))) step = [Number(found[1]) || 1, { millisecond: 'ms', second: 's', minute: 'm', hour: 'h', day: 'd', week: 'w', month: 'month' }[found[2]]];
    else if ((found = /^(excludes|includes)\s+(.*)$/.exec(line))) for (const part of found[2].split(/[\s,]+/)) (found[1] === 'excludes' ? off : work).add(part.toLowerCase());
    else if ((found = /^todayMarker\s+(.*)$/.exec(line))) today = found[1].trim() !== 'off';
    else if (/^inclusiveEndDates$/.test(line)) whole = true;
    else if ((found = /^weekday\s+(\w+)$/.exec(line))) first = Math.max(0, DAYS.findIndex(day => day.toLowerCase() === found[1].toLowerCase()));
    else if ((found = /^weekend\s+(friday|saturday)$/i.exec(line))) weekend = found[1].toLowerCase() === 'friday' ? [5, 6] : [6, 0];
    else if ((found = /^section\s+(.*)$/.exec(line))) sections.push(section = { name: found[1], tasks: [] });
    else if (/^(click|topAxis|displayMode)\b/.test(line)) continue;
    else if ((found = /^(.+?)\s*:\s*(.*)$/.exec(line))) {
      const parts = found[2].split(',').map(part => part.trim()), task = { name: found[1], number };
      while (/^(done|active|crit|milestone|vert)$/.test(parts[0])) task[parts.shift()] = true;
      const [end, start, id] = [parts.pop(), parts.pop(), parts.pop()];
      if (end === undefined || end === '') throw new Mistake('A task needs its length or its end.', number);
      // `id, 3d` has no start. The text before could be both.
      Object.assign(task, id !== undefined || start === undefined || /^(after|until)\s/.test(start) || date(start, form) !== null ? { id, start, end } : { id: start, end });
      if (!section) sections.push(section = { name: '', tasks: [] });
      section.tasks.push(task);
      tasks.push(task);
    } else wrong('a Gantt chart', line, number);
  }
  const named = new Map(tasks.filter(({ id }) => id).map(task => [task.id, task]));
  const find = (text, task) => text.split(/\s+/).slice(1).map(id => resolve(named.get(id) ?? (() => { throw new Mistake(`There is no task "${id}".`, task.number); })()));
  const resolve = task => {
    if (task.to !== undefined) return task;
    if (task.open) throw new Mistake(`The task "${task.name}" waits for itself.`, task.number);
    task.open = true;
    const before = tasks[tasks.indexOf(task) - 1];
    if (!task.start) task.from = before ? resolve(before).to : date(stamp(now, '%Y-%m-%d'), 'YYYY-MM-DD');
    else if (/^after\s/.test(task.start)) task.from = Math.max(...find(task.start, task).map(({ to }) => to));
    else task.from = date(task.start, form) ?? (() => { throw new Mistake(`"${task.start}" is no date like ${form}.`, task.number); })();
    const length = lasts(task.end);
    if (/^until\s/.test(task.end)) task.to = Math.min(...find(task.end, task).map(({ from }) => from));
    else if (length) {
      task.to = after(task.from, length);
      // Days off make a task longer.
      if (off.size) for (let day = task.from, guard = 0; day < task.to && guard < 4000; day += DAY, guard++) if (free(day)) task.to += DAY;
    } else {
      task.to = date(task.end, form) ?? (() => { throw new Mistake(`"${task.end}" is no date like ${form} and no length like 3d.`, task.number); })();
      if (whole) task.to += DAY;
    }
    task.to = Math.max(task.to, task.from);
    return task;
  };
  tasks.forEach(resolve);
  const own = settings.gantt ?? {};
  const wide = Math.min(3000, own.useWidth ?? 900), high = Math.min(60, own.barHeight ?? 22), gap = 5;
  const titles = sections.map(({ name }) => words.label(name, { room: 160 }));
  const left = Math.max(0, ...titles.map(label => label.width)) + (titles.some(label => label.width) ? 20 : 0);
  const from = Math.min(...tasks.map(task => task.from), Infinity), to = Math.max(...tasks.map(task => task.to), -Infinity);
  const bounds = new Bounds().add(0, 0, left + wide, 20);
  if (!tasks.length) return { inside: '', bounds };
  const x = time => left + (time - from) / (to - from || 1) * wide;
  const drawn = [], over = [], upright = [];
  let y = 0;
  sections.forEach(({ tasks: list }, ix) => {
    const height = Math.max(list.length * (high + gap), titles[ix].height) + gap;
    drawn.push(tag('rect', { x: 0, y, width: left + wide, height, fill: ix % 2 ? colors.back : colors.third, 'fill-opacity': 0.6 }));
    over.push(words.draw(titles[ix], 8, y + height / 2, colors.title, 'start'));
    list.forEach((task, at) => {
      const [start, end, top] = [x(task.from), x(task.to), y + gap + at * (high + gap)];
      const color = task.crit ? colors.dark ? '#c4454d' : '#e05d5d' : task.done ? colors.soft : task.active ? colors.scale[0] : colors.scale[(ix + 1) % 12];
      const fill = task.done ? colors.grid : color, look = { fill, stroke: task.crit ? color : task.done ? colors.soft : color, 'stroke-width': task.crit ? 2 : 1 };
      const label = words.label(task.name, { room: 2000, size: words.size * 0.86, italic: task.milestone });
      if (task.vert) {
        upright.push({ start, color, label });
        return;
      }
      if (task.milestone) {
        const [cx, cy, r] = [(start + end) / 2, top + high / 2, high * 0.45];
        over.push(tag('path', { d: path`M${cx},${cy - r}l${r},${r}l${-r},${r}l${-r},${-r}Z`, ...look }), words.draw(label, cx + r + 5, cy, colors.text, 'start'));
        bounds.add(cx, cy, r + 8 + label.width, 1);
        return;
      }
      over.push(tag('rect', { x: start, y: top, width: Math.max(2, end - start), height: high, rx: 3, ...look }));
      if (label.width < end - start - 6) over.push(words.draw(label, (start + end) / 2, top + high / 2, on(fill, colors.text)));
      else if (end + label.width + 8 < left + wide || start - label.width - 8 < left) {
        over.push(words.draw(label, end + 5, top + high / 2, colors.text, 'start'));
        bounds.add(end, top, label.width + 8, high);
      } else over.push(words.draw(label, start - 5, top + high / 2, colors.text, 'end'));
    });
    y += height;
  });
  for (const { start, color, label } of upright) {
    over.push(tag('path', { d: path`M${start},0V${y}`, stroke: color, 'stroke-width': 2 }), words.draw(label, start, -label.height / 2 - 2, colors.text));
    bounds.around(start, -label.height / 2, label.width, label.height + 4);
  }
  const days = (to - from) / DAY;
  if (off.size && days < 1500) for (let day = Math.floor(from / DAY) * DAY; day < to; day += DAY) {
    if (free(day)) drawn.push(tag('rect', { x: Math.max(left, x(day)), y: 0, width: Math.max(0, Math.min(x(day + DAY), left + wide) - Math.max(left, x(day))), height: y, fill: colors.grid, 'fill-opacity': 0.5 }));
  }
  const shape = axis ?? (days > 2 ? '%Y-%m-%d' : days > 0.01 ? '%H:%M' : '%H:%M:%S');
  const size = words.size * 0.8, room = words.label(stamp(from, shape), { size }).width + 16;
  for (const time of times(from, to, Math.max(1, Math.floor(wide / room)), step, first)) {
    const label = words.label(stamp(time, shape), { size });
    drawn.push(tag('path', { d: path`M${x(time)},0V${y + 4}`, stroke: colors.grid }), words.draw(label, x(time), y + 14, colors.text));
    bounds.around(x(time), y + 14, label.width + 4, label.height);
  }
  bounds.add(left, y, wide, 24);
  if (today && now >= from && now <= to) over.push(tag('path', { d: path`M${x(now)},0V${y}`, stroke: colors.dark ? '#f14c4c' : '#d00000', 'stroke-width': 1.6 }));
  return { inside: [...drawn, ...over], bounds };
}

export function journey(source, { words, colors }) {
  const sections = [], people = [];
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^section\s+(.*)$/.exec(line))) sections.push({ name: found[1], tasks: [] });
    else if ((found = /^(.+?)\s*:\s*(\d+)\s*(?::\s*(.*))?$/.exec(line))) {
      if (!sections.length) sections.push({ name: '', tasks: [] });
      const who = (found[3] ?? '').split(',').map(name => name.trim()).filter(Boolean);
      for (const name of who) if (!people.includes(name)) people.push(name);
      sections.at(-1).tasks.push({ name: found[1], score: Math.min(5, Math.max(0, Number(found[2]))), who });
    } else wrong('a journey', line, number);
  }
  const wide = 150, gap = 14, bounds = new Bounds(), drawn = [];
  const names = people.map(name => words.label(name)), left = Math.max(0, ...names.map(({ width }) => width)) + (names.length ? 50 : 0);
  names.forEach((label, ix) => {
    drawn.push(tag('circle', { cx: 8, cy: ix * 24 + 12, r: 7, fill: colors.scale[ix % 12], stroke: colors.stroke }), words.draw(label, 22, ix * 24 + 12, colors.text, 'start'));
    bounds.add(0, ix * 24, label.width + 24, 24);
  });
  let x = left;
  const high = 44, floor = 330;
  sections.forEach(({ name, tasks }, ix) => {
    const width = Math.max(1, tasks.length) * (wide + gap) - gap, color = colors.scale[(ix + 2) % 12];
    drawn.push(tag('rect', { x, y: 0, width, height: high, rx: 3, fill: color }), words.draw(words.label(name, { room: width - 10 }), x + width / 2, high / 2, on(color, colors.text)));
    tasks.forEach(({ name, score, who }, at) => {
      const start = x + at * (wide + gap), middle = start + wide / 2, y = 150 + (5 - score) * 30;
      drawn.push(tag('path', { d: path`M${middle},${high + 14 + high}V${floor}`, stroke: colors.soft, 'stroke-dasharray': '4 2' }));
      drawn.push(tag('rect', { x: start, y: high + 14, width: wide, height: high, rx: 3, fill: faint(color, colors.back) }), words.draw(words.label(name, { room: wide - 10 }), middle, high * 1.5 + 14, on(faint(color, colors.back), colors.text)));
      who.forEach((name, ix) => drawn.push(tag('circle', { cx: start + 10 + ix * 14, cy: high + 14, r: 6, fill: colors.scale[people.indexOf(name) % 12], stroke: colors.stroke })));
      // A face, the happier the higher.
      const bend = score > 3 ? 5 : score < 3 ? -5 : 0;
      drawn.push(tag('circle', { cx: middle, cy: y, r: 15, fill: '#ffd76a', stroke: '#6b5a1c' }), [-5, 5].map(dx => tag('circle', { cx: middle + dx, cy: y - 4, r: 1.6, fill: '#3b3110' })), tag('path', { d: path`M${middle - 6},${y + 6 - bend / 2}q6,${bend} 12,0`, fill: 'none', stroke: '#3b3110', 'stroke-width': 1.4 }));
    });
    bounds.add(x, 0, width, floor);
    x += width + gap;
  });
  if (sections.length) drawn.push(tag('path', { d: path`M${left},${floor}H${x + 10}l-8,-4m8,4l-8,4`, stroke: colors.line, 'stroke-width': 2, fill: 'none' }));
  bounds.add(0, 0, x + 12, floor + 6);
  return { inside: drawn, bounds };
}

export function timeline(source, { words, colors }) {
  const sections = [];
  let last = null;
  for (const { text, number } of source.lines.slice(1)) {
    const line = text.trim();
    let found;
    if ((found = /^title\s+(.*)$/.exec(line))) source.title = found[1];
    else if ((found = /^section\s+(.*)$/.exec(line))) sections.push({ name: found[1].replace(/:$/, ''), times: [] });
    else {
      const parts = line.split(/\s*:\s+|\s+:\s*|^:\s*/).map(part => part.trim());
      if (/^:/.test(line)) {
        if (!last) throw new Mistake('An event needs a time before it.', number);
        last.events.push(...parts.filter(Boolean));
      } else {
        if (!sections.length) sections.push({ name: '', times: [] });
        sections.at(-1).times.push(last = { name: parts[0], events: parts.slice(1).filter(Boolean) });
      }
    }
  }
  const wide = 160, gap = 20, bounds = new Bounds(), drawn = [], named = sections.some(({ name }) => name);
  const box = (text, x, y, width, color, least) => {
    const label = words.label(text, { room: width - 16 }), height = Math.max(least, label.height + 16);
    drawn.push(tag('rect', { x, y, width, height, rx: 4, fill: color }), words.draw(label, x + width / 2, y + height / 2, on(color, colors.text)));
    bounds.add(x, y, width, height);
    return height;
  };
  const all = sections.flatMap(({ times }) => times);
  const heads = Math.max(44, ...all.map(({ name }) => words.label(name, { room: wide - 16 }).height + 16)), top = named ? 60 : 0;
  let x = 0, count = 0;
  sections.forEach(({ name, times }, ix) => {
    const width = Math.max(1, times.length) * (wide + gap) - gap;
    if (name) box(name, x, 0, width, colors.scale[ix % 12], 44);
    times.forEach(({ name: when, events }, at) => {
      const start = x + at * (wide + gap), color = colors.scale[(named ? ix : count++) % 12];
      const line = drawn.push('') - 1;
      box(when, start, top, wide, color, heads);
      let y = top + heads + 46;
      for (const event of events) y += box(event, start, y, wide, faint(color, colors.back), 40) + 10;
      drawn[line] = tag('path', { d: path`M${start + wide / 2},${top + heads}V${y - 4}`, stroke: colors.soft, 'stroke-dasharray': '4 3' });
    });
    x += width + gap;
  });
  const y = top + heads + 22;
  drawn.push(tag('path', { d: path`M-10,${y}H${x + 8}l-9,-5m9,5l-9,5`, stroke: colors.line, 'stroke-width': 2.4, fill: 'none' }));
  bounds.add(-12, y - 6, x + 24, 12);
  return { inside: drawn, bounds };
}

export function git(source, { words, colors, settings }) {
  const own = settings.gitGraph ?? {}, main = String(own.mainBranchName ?? 'main');
  const branches = new Map([[main, { name: main, tip: null, order: Number(own.mainBranchOrder ?? 0), at: 0 }]]), commits = new Map();
  const [, way = 'LR'] = /^\s*gitGraph\s*(?:(LR|TB|BT)\s*)?:?/.exec(source.lines[0].text) ?? [];
  let current = branches.get(main), count = 0;
  const options = text => {
    const found = {};
    for (const [, key, quoted, plain] of text.matchAll(/(id|tag|type|msg|order|parent)\s*:\s*(?:"([^"]*)"|([\w.-]+))/g)) if (key === 'tag') (found.tags ??= []).push(quoted ?? plain); else found[key] = quoted ?? plain;
    return found;
  };
  const add = (more, parents) => {
    const id = more.id ?? `${count}-${((count * 7919 + 104729) * 2654435761 >>> 0).toString(16).slice(0, 7)}`;
    const commit = { ...more, id, own: more.id !== undefined, step: count++, branch: current, parents: parents.filter(Boolean) };
    commits.set(id, commit);
    current.tip = commit;
    return commit;
  };
  for (const { text, number } of [{ text: source.lines[0].text.replace(/^\s*gitGraph\s*(?:(LR|TB|BT)\s*)?:?/, ''), number: source.lines[0].number }, ...source.lines.slice(1)]) {
    const line = text.trim();
    let found;
    if (!line) continue;
    if ((found = /^commit\b\s*(.*)$/.exec(line))) {
      const more = options(found[1]);
      const message = /^"([^"]*)"$/.exec(found[1].trim());
      if (message) more.msg = message[1];
      if (more.id && commits.has(more.id)) throw new Mistake(`There is already a commit "${more.id}".`, number);
      add(more, [current.tip]);
    } else if ((found = /^branch\s+("[^"]+"|\S+)\s*(.*)$/.exec(line))) {
      const name = found[1].replace(/"/g, '');
      if (branches.has(name)) throw new Mistake(`There is already a branch "${name}".`, number);
      const order = options(found[2]).order;
      branches.set(name, current = { name, tip: current.tip, order: order === undefined ? undefined : Number(order), at: branches.size });
    } else if ((found = /^(?:checkout|switch)\s+("[^"]+"|\S+)$/.exec(line))) {
      current = branches.get(found[1].replace(/"/g, '')) ?? (() => { throw new Mistake(`There is no branch ${found[1]}.`, number); })();
    } else if ((found = /^merge\s+("[^"]+"|\S+)\s*(.*)$/.exec(line))) {
      const other = branches.get(found[1].replace(/"/g, ''));
      if (!other?.tip) throw new Mistake(`There is no branch ${found[1]} with a commit.`, number);
      if (other === current || other.tip === current.tip) throw new Mistake('There is nothing to merge here.', number);
      add({ ...options(found[2]), merge: true }, [current.tip, other.tip]);
    } else if ((found = /^cherry-pick\s+(.*)$/.exec(line))) {
      const more = options(found[1]), from = commits.get(more.id);
      if (!from) throw new Mistake('A cherry-pick needs the id of a commit.', number);
      add({ tags: more.tags ?? [`cherry-pick:${from.id}`], type: 'CHERRY' }, [current.tip, from]);
    } else wrong('a Git graph', line, number);
  }
  // Branches with a number come after those without one.
  const rows = [...branches.values()].sort((a, b) => (a.order ?? a.at / 1000) - (b.order ?? b.at / 1000) || a.at - b.at);
  const names = rows.map(({ name }) => words.label(name)), room = Math.max(...names.map(({ width }) => width)) + 34;
  const vertical = way !== 'LR', step = 50, across = vertical ? Math.max(90, room) : 70;
  const last = Math.max(0, count - 1), along = commit => 28 + (way === 'BT' ? last - commit.step : commit.step) * step;
  const place = commit => { const [a, b] = [along(commit), rows.indexOf(commit.branch) * across]; return vertical ? [b, a] : [a, b]; };
  const bounds = new Bounds(), drawn = [], dots = [], end = count * step + 24;
  const color = branch => colors.all[`git${rows.indexOf(branch) % 8}`] ?? colors.scale[rows.indexOf(branch) % 12];
  if (own.showBranches !== false) rows.forEach((branch, ix) => {
    const at = ix * across, label = names[ix];
    drawn.push(tag('path', { d: vertical ? path`M${at},0V${end}` : path`M0,${at}H${end}`, stroke: colors.soft, 'stroke-dasharray': '2 3' }));
    const [x, y] = vertical ? [at, way === 'BT' ? end + 16 : -16] : [-label.width / 2 - 16, at];
    drawn.push(tag('rect', { x: x - label.width / 2 - 8, y: y - label.height / 2 - 3, width: label.width + 16, height: label.height + 6, rx: 4, fill: color(branch) }), words.draw(label, x, y, on(color(branch), colors.text)));
    bounds.around(x, y, label.width + 20, label.height + 10).points(vertical ? [[at, 0], [at, end]] : [[0, at], [end, at]]);
  });
  for (const commit of commits.values()) {
    const [x, y] = place(commit), shade = color(commit.branch);
    commit.parents.forEach((parent, ix) => {
      const [px, py] = place(parent);
      const stroke = ix ? color(parent.branch) : shade;
      // Along the branch of the older one, and at the end over to the other.
      const r = 16, [sx, sy] = [Math.sign(x - px), Math.sign(y - py)];
      const d = px === x || py === y ? path`M${px},${py}L${x},${y}`
        : (ix > 0) !== vertical ? path`M${px},${py}H${x - sx * r}Q${x},${py} ${x},${py + sy * r}V${y}` : path`M${px},${py}V${y - sy * r}Q${px},${y} ${px + sx * r},${y}H${x}`;
      drawn.push(tag('path', { d, fill: 'none', stroke, 'stroke-width': 6, 'stroke-linecap': 'round', 'stroke-dasharray': commit.type === 'CHERRY' && ix ? '3 8' : null }));
    });
    const dot = (r, fill) => tag('circle', { cx: x, cy: y, r, fill, stroke: shade });
    if (commit.type === 'HIGHLIGHT') dots.push(tag('rect', { x: x - 10, y: y - 10, width: 20, height: 20, fill: shade }), tag('rect', { x: x - 6, y: y - 6, width: 12, height: 12, fill: colors.back }));
    else dots.push(dot(9, shade), commit.merge ? dot(5, colors.back) : '', commit.type === 'REVERSE' ? tag('path', { d: path`M${x - 5},${y - 5}l10,10m0,-10l-10,10`, stroke: colors.back, 'stroke-width': 2.4 }) : '', commit.type === 'CHERRY' ? dot(5, colors.back) : '');
    if (own.showCommitLabel !== false && commit.type !== 'CHERRY' && (!commit.merge || commit.own)) {
      const label = words.label(commit.id, { size: words.size * 0.78, room: 300 });
      const turned = !vertical && own.rotateCommitLabel !== false;
      if (vertical) dots.push(words.draw(label, x + 16, y, colors.text, 'start'));
      else dots.push(turned ? tag('g', { transform: `translate(${x - 4},${y + 18}) rotate(-45)` }, words.draw(label, 0, 0, colors.text, 'end')) : words.draw(label, x, y + 20, colors.text));
      if (vertical) bounds.add(x, y - 8, label.width + 20, 16);
      else bounds.add(turned ? x - label.width * 0.72 - 8 : x - label.width / 2, y, 10, turned ? label.width * 0.72 + 26 : 30);
    }
    (commit.tags ?? []).forEach((name, ix) => {
      const label = words.label(name, { size: words.size * 0.78 }), [tx, ty] = vertical ? [x - label.width / 2 - 22, y - ix * 22] : [x, y - 26 - ix * 22];
      dots.push(tag('rect', { x: tx - label.width / 2 - 6, y: ty - 9, width: label.width + 12, height: 18, rx: 3, fill: colors.fill, stroke: colors.stroke }), words.draw(label, tx, ty, colors.onFill));
      bounds.around(tx, ty, label.width + 16, 20);
    });
    bounds.around(x, y, 24, 24);
  }
  return { inside: [...drawn, ...dots], bounds };
}

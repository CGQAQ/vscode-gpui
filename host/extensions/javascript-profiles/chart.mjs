// The chart of a profile: a row for each depth of calls, and a bar for each
// call, from left to right as time went by or as wide as what it took.
import { make } from './table.mjs';
import { isFile, ownerOf } from './rows.mjs';

const ROW = 20, AXIS = 22, FOOT = 8;

/** Whose code the colors stand for, in the order of the legend. */
export const owners = [['own', 'Program'], ['package', 'Packages'], ['runtime', 'Runtime'], ['native', 'Native']];

/** Marks for an axis: at most so many, at round numbers. */
export function marks(from, to, most) {
  const wide = (to - from) / Math.max(1, most), power = 10 ** Math.floor(Math.log10(Math.max(1e-9, wide)));
  const step = [1, 2, 5, 10].map(n => n * power).find(step => step >= wide) ?? power * 10, list = [];
  for (let at = Math.ceil(from / step) * step; at <= to; at += step) list.push(at);
  return list;
}

/** The place of the first bar of a row that ends after `from`. */
function firstAfter(row, from) {
  let low = 0, high = row.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (row[middle][1] <= from) low = middle + 1;
    else high = middle;
  }
  return low;
}

export class Chart {
  #from = 0; #to; #top = 0; #over; #chosen; #frame; #drag; #found;

  /** `tell(node, bar)` gives the lines of the tooltip, and `open` shows the source of a node. */
  constructor({ model, bars, measure, tell, open, label }) {
    Object.assign(this, { model, bars, measure, tell, open });
    this.#to = this.whole = Math.max(1, model.all);
    this.owner = model.functions.map(ownerOf);
    this.canvas = make('canvas', { tabindex: '0', role: 'application', 'aria-label': label, 'aria-describedby': 'chart-help',
      keydown: event => this.#key(event), wheel: event => this.#wheel(event), dblclick: event => this.#openAt(event),
      pointerdown: event => this.#down(event), pointermove: event => this.#move(event), pointerup: () => { this.#drag = undefined; }, pointerleave: () => this.#show(),
      focus: () => this.draw(), blur: () => this.draw() });
    this.tip = make('div', { class: 'tip', hidden: true });
    this.said = make('div', { class: 'said', 'aria-live': 'polite' });
    const used = new Set(model.fn.map(number => this.owner[number]));
    const legend = make('div', { class: 'legend' }, ...owners.filter(([name]) => used.has(name)).map(([name, title]) => make('span', {}, make('i', { class: name }), title)));
    const help = make('span', { class: 'help', id: 'chart-help' }, 'Wheel or + and - to zoom, drag or A and D to move, arrows to choose, Enter to open the source');
    this.element = make('div', { class: 'chart' }, make('div', { class: 'above' }, legend, help), make('div', { class: 'room' }, this.canvas, this.tip), this.said);
    new ResizeObserver(() => this.draw()).observe(this.canvas);
  }

  /** Functions that a filter has found stand out. */
  find(found) {
    this.#found = found;
    this.draw();
  }

  get view() { return [this.#from, this.#to]; }

  draw() {
    this.#frame ??= requestAnimationFrame(() => {
      this.#frame = undefined;
      this.#paint();
    });
  }

  #x(value) { return (value - this.#from) / (this.#to - this.#from) * this.canvas.clientWidth; }
  #value(x) { return this.#from + x / this.canvas.clientWidth * (this.#to - this.#from); }

  #paint() {
    const { canvas, bars, model, measure } = this, { clientWidth: width, clientHeight: height } = canvas;
    if (!width || !height) return;
    const scale = devicePixelRatio || 1, paper = canvas.getContext('2d'), style = getComputedStyle(this.element), color = name => style.getPropertyValue(name).trim();
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
    paper.scale(scale, scale);
    paper.clearRect(0, 0, width, height);
    paper.font = `11px ${style.fontFamily}`;
    paper.textBaseline = 'middle';
    const colors = Object.fromEntries(owners.map(([name]) => [name, color('--' + name)])), ink = color('--ink'), line = color('--line'), text = style.color;
    const lines = marks(this.#from, this.#to, width / 110);
    paper.fillStyle = line;
    for (const at of lines) paper.fillRect(Math.round(this.#x(at)), 0, 1, height);
    paper.save();
    paper.beginPath();
    paper.rect(0, AXIS, width, height - AXIS);
    paper.clip();
    const first = Math.max(0, Math.floor(this.#top / ROW)), end = Math.min(bars.length, Math.ceil((this.#top + height - AXIS) / ROW));
    for (let depth = first; depth < end; depth++) {
      const row = bars[depth], y = AXIS + depth * ROW - this.#top;
      let done = -1;
      for (let i = firstAfter(row, this.#from); i < row.length && row[i][0] < this.#to; i++) {
        const [from, to, node] = row[i], number = model.fn[node], x = Math.max(0, this.#x(from)), right = Math.min(width, this.#x(to));
        // Many short calls share a pixel, and one of them is enough.
        if (right <= done) continue;
        const wide = Math.max(1, right - x - (right - x > 3 ? 1 : 0));
        paper.globalAlpha = this.#found && !this.#found[number] ? 0.25 : 1;
        paper.fillStyle = colors[this.owner[number]];
        paper.fillRect(x, y, wide, ROW - 1);
        if (wide > 26) {
          paper.fillStyle = ink;
          paper.save();
          paper.beginPath();
          paper.rect(x, y, wide - 3, ROW);
          paper.clip();
          paper.fillText(model.functions[number].name, x + 4, y + ROW / 2);
          paper.restore();
        }
        done = Math.floor(x + wide);
      }
    }
    paper.globalAlpha = 1;
    for (const [mark, thick] of [[this.#over, 1], [this.#chosen, 2]]) {
      if (!mark) continue;
      const [from, to] = bars[mark.depth][mark.at], x = Math.max(1, this.#x(from)), right = Math.min(width - 1, this.#x(to));
      if (right < 0 || x > width) continue;
      paper.strokeStyle = thick === 2 ? color('--focus') : text;
      paper.lineWidth = thick;
      paper.strokeRect(x, AXIS + mark.depth * ROW - this.#top, Math.max(2, right - x), ROW - 1);
    }
    paper.restore();
    paper.fillStyle = color('--quiet');
    for (const at of lines) paper.fillText(measure(at).replace(/\.0+ /, ' '), this.#x(at) + 4, AXIS / 2);
  }

  /** The bar at a place of the canvas. */
  #at({ offsetX, offsetY }) {
    const depth = Math.floor((offsetY - AXIS + this.#top) / ROW), row = offsetY >= AXIS && this.bars[depth];
    if (!row) return;
    const near = (this.#to - this.#from) / this.canvas.clientWidth, value = this.#value(offsetX), at = firstAfter(row, value - near);
    return row[at] && row[at][0] <= value + near ? { depth, at } : undefined;
  }

  #show(mark, event) {
    const same = mark?.depth === this.#over?.depth && mark?.at === this.#over?.at;
    this.#over = mark;
    this.tip.hidden = !mark;
    if (!same) {
      if (mark) this.tip.replaceChildren(...this.#words(mark).map((text, i) => make(i ? 'div' : 'b', {}, text)));
      this.canvas.style.cursor = mark && isFile(this.model.functions[this.model.fn[this.bars[mark.depth][mark.at][2]]].place) ? 'pointer' : 'default';
      this.draw();
    }
    if (!mark) return;
    const { clientWidth, clientHeight } = this.canvas, { offsetWidth, offsetHeight } = this.tip;
    this.tip.style.left = `${Math.max(0, Math.min(clientWidth - offsetWidth - 4, event.offsetX + 12))}px`;
    this.tip.style.top = `${event.offsetY + 18 + offsetHeight > clientHeight ? Math.max(0, event.offsetY - offsetHeight - 8) : event.offsetY + 18}px`;
  }

  #words({ depth, at }) {
    const bar = this.bars[depth][at];
    return this.tell(bar[2], bar);
  }

  #down(event) {
    if (event.button) return;
    this.canvas.setPointerCapture(event.pointerId);
    this.#drag = { x: event.offsetX, y: event.offsetY, from: this.#from, to: this.#to, top: this.#top };
    this.#choose(this.#at(event));
  }

  #move(event) {
    const drag = this.#drag;
    if (!drag) return this.#show(this.#at(event), event);
    if (Math.abs(event.offsetX - drag.x) + Math.abs(event.offsetY - drag.y) < 4) return;
    this.#show();
    const wide = drag.to - drag.from;
    this.#go(drag.from - (event.offsetX - drag.x) / this.canvas.clientWidth * wide, wide);
    this.#scroll(drag.top - (event.offsetY - drag.y));
  }

  #openAt(event) {
    const mark = this.#at(event);
    if (mark) this.open(this.bars[mark.depth][mark.at][2], event);
  }

  #go(from, wide) {
    wide = Math.min(this.whole, Math.max(this.whole / 1e6, wide, 1));
    this.#from = Math.min(Math.max(0, from), this.whole - wide);
    this.#to = this.#from + wide;
    this.draw();
  }

  #scroll(top) {
    this.#top = Math.min(Math.max(0, top), Math.max(0, this.bars.length * ROW + AXIS + FOOT - this.canvas.clientHeight));
    this.draw();
  }

  #zoom(by, x = this.canvas.clientWidth / 2) {
    const wide = (this.#to - this.#from) * by, value = this.#value(x);
    this.#go(value - x / this.canvas.clientWidth * wide, wide);
  }

  #wheel(event) {
    event.preventDefault();
    this.#show();
    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      const wide = this.#to - this.#from;
      this.#go(this.#from + (event.deltaX || event.deltaY) / this.canvas.clientWidth * wide, wide);
    } else if (event.altKey) this.#scroll(this.#top + event.deltaY);
    else this.#zoom(1.0015 ** event.deltaY, event.offsetX);
  }

  /** Marks a bar, brings it into view and says what it is. */
  #choose(mark, show) {
    this.#chosen = mark;
    this.said.textContent = mark ? this.#words(mark).join(', ') : '';
    if (mark && show) {
      const [from, to] = this.bars[mark.depth][mark.at], wide = this.#to - this.#from, y = mark.depth * ROW;
      if (to <= this.#from || from >= this.#to) this.#go((from + to) / 2 - wide / 2, wide);
      if (y < this.#top) this.#scroll(y);
      else if (y + ROW + AXIS > this.#top + this.canvas.clientHeight) this.#scroll(y + ROW + AXIS - this.canvas.clientHeight);
    }
    this.draw();
  }

  #key(event) {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const { bars } = this, now = this.#chosen, wide = this.#to - this.#from;
    const under = depth => {
      const row = bars[depth];
      if (!row) return;
      const [from, to] = bars[now.depth][now.at], at = firstAfter(row, from);
      return row[at]?.[0] < to ? { depth, at } : undefined;
    };
    const steps = {
      ArrowRight: () => now ? now.at + 1 < bars[now.depth].length && { depth: now.depth, at: now.at + 1 } : bars[0]?.length && { depth: 0, at: firstAfter(bars[0], this.#from) },
      ArrowLeft: () => now ? now.at > 0 && { depth: now.depth, at: now.at - 1 } : bars[0]?.length && { depth: 0, at: 0 },
      ArrowDown: () => now ? under(now.depth + 1) : bars[0]?.length && { depth: 0, at: 0 },
      ArrowUp: () => now && now.depth > 0 && under(now.depth - 1),
    };
    if (steps[event.key]) {
      const mark = steps[event.key]();
      if (mark && bars[mark.depth][mark.at]) this.#choose(mark, true);
    } else if (event.key === 'Enter' && now) this.open(bars[now.depth][now.at][2], event);
    else if (event.key === '+' || event.key === '=' || event.key === 'w') this.#zoom(0.7, now && Math.min(this.canvas.clientWidth, Math.max(0, this.#x(bars[now.depth][now.at][0]))));
    else if (event.key === '-' || event.key === 's') this.#zoom(1 / 0.7);
    else if (event.key === 'a') this.#go(this.#from - wide / 5, wide);
    else if (event.key === 'd') this.#go(this.#from + wide / 5, wide);
    else if (event.key === 'Home') this.#go(0, this.whole);
    else return;
    event.preventDefault();
  }
}

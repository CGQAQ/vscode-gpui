// A table whose rows can open. Only the rows that somebody can see are drawn,
// since a profile can have thousands of them.
const HEIGHT = 22, SPARE = 8;

let last = 0;

/** An element with attributes, functions for its events, and what is in it. */
export function make(tag, attributes = {}, ...inside) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (value === undefined || value === false) continue;
    if (typeof value === 'function') element.addEventListener(name, value);
    else element.setAttribute(name, value === true ? '' : value);
  }
  element.append(...inside.filter(part => part !== undefined));
  return element;
}

export class Table {
  #tops = []; #rows = []; #current = 0; #sort; #drawn; #id = `table${++last}`;

  /**
   * `columns` have a `title`, a `value` to sort by, `text(row)`, and `part(row)`
   * from 0 to 1 for the bar behind a number. One of them has the `tree`.
   */
  constructor({ label, columns, sort, open, link, sorted }) {
    Object.assign(this, { columns, open, link, sorted });
    this.#sort = sort;
    this.head = make('div', { class: 'head', role: 'row' }, ...columns.map((column, at) => {
      const button = make('button', { type: 'button', tabindex: '-1', click: () => this.sortBy(at) }, column.title);
      return make('div', { class: `cell ${column.kind ?? ''}`, role: 'columnheader', 'data-column': at }, button);
    }));
    this.body = make('div', { class: 'body', role: 'rowgroup' });
    this.scroll = make('div', { class: 'scroll' }, this.body);
    this.element = make('div', { class: 'table', role: 'treegrid', tabindex: '0', 'aria-label': label, keydown: event => this.#key(event),
      focus: () => this.#draw(), blur: () => this.#draw() }, this.head, this.scroll);
    this.scroll.addEventListener('scroll', () => this.#draw());
    new ResizeObserver(() => this.#draw()).observe(this.scroll);
    this.#showSort();
  }

  get rows() { return this.#rows; }
  get sort() { return this.#sort; }

  /** Shows other rows. Those that were open open again, as far as they are still there. */
  fill(tops, keep) {
    const opened = keep ? this.#openNames() : undefined, current = keep && this.#rows[this.#current];
    for (const row of this.#rows) row.opened = false;
    this.#tops = tops;
    this.#rows = this.#sorted(tops.map(row => Object.assign(row, { depth: 0 })));
    if (opened?.size) {
      for (let at = 0; at < this.#rows.length; at++) {
        const row = this.#rows[at];
        if (row.more && !row.ask && opened.has(this.#way(row))) this.#insert(at);
      }
    }
    const way = current && this.#way(current), at = way ? this.#rows.findIndex(row => this.#way(row) === way) : 0;
    this.#current = Math.max(0, at);
    if (!keep) this.scroll.scrollTop = 0;
    this.#draw(true);
  }

  sortBy(at) {
    const { by, down } = this.#sort;
    this.#sort = by === at ? { by, down: !down } : { by: at, down: !this.columns[at].words };
    this.#showSort();
    this.fill(this.#tops, true);
    this.go(0);
    this.sorted?.(this.#sort);
  }

  /** The order as long as nobody chose one. */
  start(by) {
    this.#sort = { by, down: true };
    this.#showSort();
  }

  #way(row) {
    const parts = [];
    for (let at = row; at; at = at.above) parts.push(at.key ?? at.fn ?? at.node);
    return parts.join('<');
  }

  #openNames() { return new Set(this.#rows.filter(row => row.opened).map(row => this.#way(row))); }

  #showSort() {
    for (const cell of this.head.children) {
      const at = Number(cell.dataset.column), on = at === this.#sort.by;
      cell.setAttribute('aria-sort', on ? this.#sort.down ? 'descending' : 'ascending' : 'none');
    }
  }

  #sorted(rows) {
    const { by, down } = this.#sort, { value } = this.columns[by], sign = down ? -1 : 1;
    // What says how many more there are stays at the end.
    return rows.sort((a, b) => {
      if (a.rest || b.rest) return Boolean(a.rest) - Boolean(b.rest);
      const x = value(a), y = value(b);
      return sign * (typeof x === 'string' ? x.localeCompare(y) : x - y) || a.name.localeCompare(b.name);
    });
  }

  #insert(at) {
    const row = this.#rows[at];
    row.opened = true;
    const below = this.#sorted(row.children().map(child => Object.assign(child, { depth: row.depth + 1, above: row })));
    this.#rows.splice(at + 1, 0, ...below);
  }

  /** Opens or closes a row. Some have to ask for what is in them. */
  async toggle(at, open) {
    const row = this.#rows[at];
    if (!row?.more || row.busy || open === Boolean(row.opened)) return;
    if (row.opened) {
      row.opened = false;
      let end = at + 1;
      while (this.#rows[end]?.depth > row.depth) end++;
      this.#rows.splice(at + 1, end - at - 1);
      if (this.#current > at) this.#current = Math.max(at, this.#current - (end - at - 1));
    } else if (row.ask) {
      row.busy = true;
      this.#draw(true);
      const rows = await row.ask();
      row.busy = false;
      const now = this.#rows.indexOf(row);
      if (now < 0) return;
      row.opened = true;
      this.#rows.splice(now + 1, 0, ...rows.map(child => Object.assign(child, { depth: row.depth + 1, above: row })));
    } else this.#insert(at);
    this.#draw(true);
  }

  /** A row that stands for more rows makes room for them. */
  async more(at) {
    const row = this.#rows[at], rows = await row.rest(), now = this.#rows.indexOf(row);
    if (now < 0) return;
    this.#rows.splice(now, 1, ...rows.map(child => Object.assign(child, { depth: row.depth, above: row.above })));
    this.#draw(true);
  }

  #use(at, event) {
    const row = this.#rows[at];
    if (row?.rest) void this.more(at);
    else if (row && this.link?.(row)) this.open(row, event);
    else void this.toggle(at);
  }

  #key(event) {
    const { key, target } = event, page = Math.max(1, Math.floor(this.scroll.clientHeight / HEIGHT) - 1), row = this.#rows[this.#current];
    if (target !== this.element || event.ctrlKey || event.metaKey || event.altKey) return;
    const goals = { ArrowDown: this.#current + 1, ArrowUp: this.#current - 1, PageDown: this.#current + page, PageUp: this.#current - page, Home: 0, End: this.#rows.length - 1 };
    if (key in goals) this.go(goals[key]);
    else if (key === 'ArrowRight') row?.opened ? this.go(this.#current + 1) : void this.toggle(this.#current, true);
    else if (key === 'ArrowLeft') row?.opened ? void this.toggle(this.#current, false) : row?.above && this.go(this.#rows.indexOf(row.above));
    else if (key === ' ') void (row?.rest ? this.more(this.#current) : this.toggle(this.#current));
    else if (key === 'Enter') this.#use(this.#current, event);
    else return;
    event.preventDefault();
  }

  go(at) {
    this.#current = Math.min(Math.max(0, at), Math.max(0, this.#rows.length - 1));
    const top = this.#current * HEIGHT, { scrollTop, clientHeight } = this.scroll;
    if (top < scrollTop) this.scroll.scrollTop = top;
    else if (top + HEIGHT > scrollTop + clientHeight) this.scroll.scrollTop = top + HEIGHT - clientHeight;
    this.#draw(true);
  }

  #draw(changed) {
    const first = Math.max(0, Math.floor(this.scroll.scrollTop / HEIGHT) - SPARE);
    const end = Math.min(this.#rows.length, Math.ceil((this.scroll.scrollTop + this.scroll.clientHeight) / HEIGHT) + SPARE);
    const drawn = `${first} ${end}`;
    this.element.toggleAttribute('data-focused', document.activeElement === this.element);
    if (!changed && drawn === this.#drawn) return;
    this.#drawn = drawn;
    this.body.style.height = `${this.#rows.length * HEIGHT}px`;
    this.element.setAttribute('aria-rowcount', this.#rows.length + 1);
    this.body.replaceChildren(...this.#rows.slice(first, end).map((row, i) => this.#line(row, first + i)));
    if (this.#rows.length) this.element.setAttribute('aria-activedescendant', `${this.#id}-${this.#current}`);
    else this.element.removeAttribute('aria-activedescendant');
  }

  #line(row, at) {
    const current = at === this.#current;
    const line = make('div', { class: `row${current ? ' current' : ''}`, role: 'row', id: `${this.#id}-${at}`, style: `top: ${at * HEIGHT}px`,
      'aria-level': row.depth + 1, 'aria-rowindex': at + 2, 'aria-selected': String(current), 'aria-expanded': row.more ? String(Boolean(row.opened)) : undefined,
      mousedown: event => {
        event.preventDefault();
        this.element.focus({ preventScroll: true });
        this.go(at);
      },
      dblclick: event => { if (!event.target.closest('a, .twistie')) void this.toggle(at); } });
    if (row.rest) {
      line.append(make('div', { class: 'cell tree', role: 'gridcell', style: `padding-left: ${row.depth * 12 + 24}px`, 'aria-colspan': this.columns.length },
        make('a', { click: () => void this.more(at) }, row.name)));
      return line;
    }
    for (const { kind = '', text, part, note } of this.columns) {
      const cell = make('div', { class: `cell ${kind}`, role: 'gridcell' }), words = text(row);
      if (part) cell.append(make('span', { class: 'bar', style: `width: ${Math.min(100, part(row) * 100)}%` }), make('span', { class: 'number' }, words), make('span', { class: 'share' }, note(row)));
      else if (kind.includes('tree')) {
        cell.append(make('span', { class: 'indent', style: `width: ${row.depth * 12}px` }), make('span', { class: `twistie${row.more ? row.opened ? ' open' : ' closed' : ''}${row.busy ? ' busy' : ''}`, 'aria-hidden': 'true',
          click: () => void this.toggle(at) }), ...Array.isArray(words) ? words : [make('span', { title: words }, words)]);
      } else if (this.link?.(row)) cell.append(make('a', { title: words, click: event => this.open(row, event) }, words));
      else cell.append(make('span', { title: words }, words));
      line.append(cell);
    }
    return line;
  }
}

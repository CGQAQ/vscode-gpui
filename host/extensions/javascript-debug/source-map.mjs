// Source maps say which place of the code that runs comes from which place of
// the code that somebody wrote. Lines and columns count from 0 here.

const DIGITS = new Int8Array(128).fill(-1);
[...'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'].forEach((c, i) => { DIGITS[c.charCodeAt(0)] = i; });

/** Adds the places of `mappings` to `rows` as [line, column, source, line there, column there]. */
function decode(mappings, rows, { line, column, sources }) {
  let source = 0, fromLine = 0, fromColumn = 0, at = 0;
  const number = () => {
    let value = 0, shift = 0, digit;
    do {
      digit = DIGITS[mappings.charCodeAt(at++)];
      if (!(digit >= 0)) throw new Error('A source map has a wrong character.');
      value |= (digit & 31) << shift;
      shift += 5;
    } while (digit & 32);
    return value & 1 ? -(value >>> 1) : value >>> 1;
  };
  while (at < mappings.length) {
    const c = mappings[at];
    if (c === ';') {
      line++;
      column = 0;
      at++;
      continue;
    }
    if (c === ',') {
      at++;
      continue;
    }
    column += number();
    if (at >= mappings.length || mappings[at] === ',' || mappings[at] === ';') {
      rows.push([line, column, -1, 0, 0]);
      continue;
    }
    source += number();
    fromLine += number();
    fromColumn += number();
    rows.push([line, column, sources + source, fromLine, fromColumn]);
    // The name of a variable is not used.
    if (at < mappings.length && mappings[at] !== ',' && mappings[at] !== ';') number();
  }
}

const order = (a, b) => a[0] - b[0] || a[1] - b[1];

/** The last row that isn't behind a place, in rows with the order of the two columns at `x`. */
function before(rows, line, column, x) {
  let low = 0, high = rows.length;
  while (low < high) {
    const middle = (low + high) >> 1, row = rows[middle];
    if (row[x] < line || (row[x] === line && row[x + 1] <= column)) low = middle + 1;
    else high = middle;
  }
  return low - 1;
}

export class SourceMap {
  #json; #rows; #own = new Map();
  /** The files: `name` as the map has it, and their `text` if the map brings it. */
  sources = [];

  constructor(json) {
    this.#json = json;
    for (const { map } of this.#sections()) {
      for (const [i, name] of (map.sources ?? []).entries()) {
        const root = map.sourceRoot ? map.sourceRoot.replace(/\/?$/, '/') : '';
        this.sources.push({ name: root + (name ?? ''), text: map.sourcesContent?.[i] ?? undefined });
      }
    }
  }

  #sections() {
    return this.#json.sections ?? [{ offset: { line: 0, column: 0 }, map: this.#json }];
  }

  get rows() {
    if (this.#rows) return this.#rows;
    const rows = [];
    let sources = 0;
    try {
      for (const { offset, map } of this.#sections()) {
        decode(map.mappings ?? '', rows, { ...offset, sources });
        sources += map.sources?.length ?? 0;
      }
    } catch { /* What came before the mistake is right. */ }
    this.#json = undefined;
    // Nearly all are in this order already.
    if (rows.some((row, i) => i && order(rows[i - 1], row) > 0)) rows.sort(order);
    return this.#rows = rows;
  }

  /** Where a place comes from: `{ source, line, column }`. */
  original(line, column) {
    const row = this.rows[before(this.rows, line, column, 0)];
    if (!row || row[0] !== line || row[2] < 0) return;
    return { source: row[2], line: row[3], column: row[4] };
  }

  #of(source) {
    let own = this.#own.get(source);
    if (!own) {
      own = this.rows.filter(row => row[2] === source).sort((a, b) => a[3] - b[3] || a[4] - b[4] || order(a, b));
      this.#own.set(source, own);
    }
    return own;
  }

  /**
   * What a place of a file became, `[{ line, column }]`. One place can be there
   * more than once. A line without code leads to the next one.
   */
  generated(source, line, column = 0) {
    const own = this.#of(source);
    let first = own[before(own, line, column - 1, 3) + 1];
    // Behind the last place of a line, that one is meant.
    if (column && first?.[3] !== line) {
      const last = own[before(own, line, column, 3)];
      if (last?.[3] === line) first = last;
    }
    if (!first) return [];
    const same = own.filter(row => row[3] === first[3] && row[4] === first[4]);
    // Several places beside each other in one line are parts of one expression.
    return same.filter((row, i) => !same.slice(0, i).some(other => other[0] === row[0]))
      .map(([line, column]) => ({ line, column }));
  }
}

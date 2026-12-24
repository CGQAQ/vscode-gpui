// What the outputs of a cell show, and their text for the clipboard or an
// editor. The model keeps every item of an output. The workbench gets one of
// them, and its text for when it can't be drawn.
import { isTextStreamMime } from 'vs/base/common/mime.js';
import { MimeTypeDisplayOrder } from 'vs/workbench/contrib/notebook/common/notebookCommon.js';

const errorMime = 'application/vnd.code.notebook.error';
const maxText = 256 * 1024;
const maxCell = 1024 * 1024;
const maxPlain = 64 * 1024;
const maxOutputs = 500;
const maxCopy = 100_000;
/** What the workbench draws itself, and how large it can be. */
const native = new Map([
  ['image/png', 8 * 1024 * 1024], ['image/jpeg', 8 * 1024 * 1024], ['text/markdown', 256 * 1024],
  ['application/json', maxText], [errorMime, Infinity], ['text/plain', Infinity],
]);
/** Stands for the cell of an output that an editor of its own shows. */
const ALONE = -1;
const drawn = new Set(['image/png', 'image/jpeg', 'text/markdown']);
const copied = ['text/latex', 'text/html', errorMime, 'application/vnd.code.notebook.stdout',
  'application/x.notebook.stdout', 'application/x.notebook.stream', 'application/vnd.code.notebook.stderr',
  'application/x.notebook.stderr', 'text/plain', 'text/markdown', 'application/json'];
const endings = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/jpg': 'jpg', 'image/gif': 'gif',
  'image/svg+xml': 'svg', 'image/webp': 'webp', 'image/bmp': 'bmp', 'image/tiff': 'tiff' };

const bytes = item => Buffer.from(item.valueBytes.buffer);
const base64 = item => bytes(item).toString('base64');
const decode = item => bytes(item).toString('utf8');

/** Outputs in the order they appear. Printed text that follows more printed
 * text goes on where that ended. */
export function groups({ outputs }) {
  const found = [];
  for (const output of outputs) {
    if (!output.items.length) continue;
    const stream = output.items.find(item => isTextStreamMime(item.mime));
    const last = found.at(-1);
    if (stream && last?.stream) last.items.push(stream);
    else found.push({ id: output.outputId, output, stream: !!stream, items: stream ? [stream] : output.items });
  }
  return found;
}

/** The colors of IPython are made for a dark terminal. Only keep those that
 * a theme can replace. A hostile file can have any text here, so no pattern
 * may look at a line more than once. */
export function cleanStack(stack) {
  const lines = stack.split('\n');
  return lines.map((line, at) => {
    const text = line.replace(/\u001b\[4\dm/g, '')
      .replace(/(?<=\u001b\[[\d;]*?);4\d(?=m)/g, '')
      .replace(/\u001b\[38;[\d;]*m/g, '\u001b[39m');
    if (at === lines.length - 1) return text;
    return text.replace(/(;32m[ ->]*?)(\d+)(.*)/, (_, prefix, number, rest) =>
      prefix + number + rest.replace(/\u001b\[3\d+m/g, '\u001b[39m'));
  }).join('\n');
}

function readError(text) {
  try {
    const { name, message, stack } = JSON.parse(text) ?? {};
    const header = name && message ? `${name}: ${message}` : name || message || '';
    return { header: String(header), stack: typeof stack === 'string' ? stack : '' };
  } catch {
    return { header: text, stack: '' };
  }
}

function pretty(text) {
  try { return JSON.stringify(JSON.parse(text), null, 2); } catch { return text; }
}

/** The start and the end of a text that is too long to show. */
export function clip(text, most) {
  if (text.length <= most) return { text };
  const start = text.lastIndexOf('\n', most / 4);
  const end = text.indexOf('\n', text.length - most * 3 / 4);
  const head = text.slice(0, start > 0 ? start : most / 4);
  const tail = text.slice(end > 0 ? end + 1 : text.length - most * 3 / 4);
  return { text: (head + '\n...\n' + tail).toWellFormed(), cut: true };
}

export function createOutputs({ renderers, displayOrder }) {
  let order = new MimeTypeDisplayOrder(displayOrder());

  /** Every way to show an output, best first. */
  function choices(book, { items, stream }) {
    if (stream) return [{ mime: items[0].mime }];
    const found = order.sort(new Set(items.map(item => item.mime))).flatMap(mime => {
      const ways = renderers.matching(book, mime, native.has(mime));
      return ways.length ? ways : [{ mime, missing: true }];
    });
    return [...found.filter(way => !way.missing), ...found.filter(way => way.missing)];
  }

  function pickFirst(book, group, ways) {
    const picked = book.picks.get(group.id);
    const index = picked ? ways.findIndex(({ mime, id }) => mime === picked.mime && id === picked.id) : -1;
    return index > 0 ? [ways[index], ...ways.toSpliced(index, 1)] : ways;
  }

  function fallback({ items }) {
    const plain = items.find(item => item.mime === 'text/plain') ?? items.find(item => item.mime.startsWith('text/x-'));
    return plain ? decode(plain) : '[' + items[0].mime.slice(0, 96) + ']';
  }

  function show(book, handle, group, budget) {
    const { id, output, items, stream } = group;
    const ways = choices(book, group);
    const part = { id };
    if (ways.length > 1) part.choices = ways.length;
    if (typeof output.metadata?.scrollable === 'boolean') part.scrolls = output.metadata.scrollable;
    if (stream) return { ...part, text: items.map(decode).join('') };
    for (const way of pickFirst(book, group, ways)) {
      const item = items.find(({ mime }) => mime === way.mime);
      const size = item.valueBytes.byteLength;
      if (way.missing) {
        return { ...part, mime: way.mime, text: way.mime.startsWith('text/') ? decode(item) : fallback(group) };
      }
      if (size > (native.get(way.mime) ?? Infinity) && !way.id) continue;
      if (way.id) {
        const custom = renderers.attach(book, handle, output, item, way.id, budget);
        if (custom) return { ...part, text: fallback(group), ...custom };
      } else if (drawn.has(way.mime)) {
        if (!size || size > budget.bytes) continue;
        budget.bytes -= size;
        return { ...part, text: fallback(group), mime: way.mime, data: base64(item) };
      } else if (way.mime === errorMime) {
        const { header, stack } = readError(decode(item));
        return { ...part, mime: way.mime, text: stack ? cleanStack(stack) : header, ...(stack && { header }) };
      } else {
        const text = decode(item);
        return { ...part, mime: way.mime, text: way.mime === 'application/json' ? pretty(text) : text };
      }
    }
    return { ...part, text: fallback(group) };
  }

  /** `output` is the text of all outputs. The parts are only there if they
   * show more than that. */
  function preview(book, cell, budget) {
    const all = groups(cell);
    const parts = [];
    let room = maxCell;
    for (const group of all.slice(0, maxOutputs)) {
      const part = show(book, cell.handle, group, budget);
      Object.assign(part, clip(part.text, Math.max(1024, Math.min(room, maxText))));
      room -= part.text.length;
      parts.push(part);
    }
    if (all.length > maxOutputs) parts.push({ text: `There are more than ${maxOutputs} outputs.`, cut: true });
    let output = '';
    for (const { text } of parts) {
      output += text.slice(0, maxPlain + 1 - output.length);
      if (output && !output.endsWith('\n')) output += '\n';
      if (output.length > maxPlain) {
        output = output.slice(0, maxPlain).replace(/[\uD800-\uDBFF]$/, '') + '…';
        break;
      }
    }
    output = output.trimEnd();
    const simple = ({ mime, renderer, data, choices, cut, scrolls }) =>
      (!mime || mime === 'text/plain') && !renderer && !data && !choices && !cut && scrolls === undefined;
    if (!parts.length || (parts.length === 1 && simple(parts[0]) && parts[0].text.length <= maxPlain)) return { output };
    return { output, previews: parts };
  }

  /** The output that a command is for, or the first one of the cell. */
  const find = (cell, id) => groups(cell).find(group => id === undefined || group.id === id);

  function shown(book, group) {
    return pickFirst(book, group, choices(book, group))[0];
  }

  function itemText(item, whole) {
    let data = bytes(item);
    const cut = !whole && data.length > maxCopy;
    if (cut) data = data.subarray(0, maxCopy);
    let text = data.toString('utf8');
    if (cut) return text + '...(truncated)';
    if (item.mime === errorMime) {
      const { header, stack } = readError(text);
      text = (stack || header).replace(/\u001b\[[0-9;]*m/gi, '');
    }
    return text.trim();
  }

  function textOf(book, group, whole = false) {
    if (group.stream) return group.items.map(decode).join('').trim();
    const { mime } = shown(book, group);
    const item = group.items.find(item => item.mime === mime && copied.includes(mime))
      ?? group.items.find(item => copied.includes(item.mime));
    return item && itemText(item, whole);
  }

  return {
    preview, find,
    /** The setting changed. Outputs only have to be drawn again if so. */
    reorder() {
      const next = new MimeTypeDisplayOrder(displayOrder());
      if (next.toArray().join('\n') === order.toArray().join('\n')) return false;
      order = next;
      return true;
    },
    order: () => order.toArray(),

    /** Copying a picture copies the picture. */
    copy(book, group) {
      const { mime } = group.stream ? {} : shown(book, group);
      if (mime === 'image/png' || mime === 'image/jpeg') {
        return { mime, data: base64(group.items.find(item => item.mime === mime)) };
      }
      const text = textOf(book, group);
      return text === undefined ? undefined : { text };
    },
    /** What selecting all outputs of a cell copies. */
    copyAll(book, cell) {
      const all = groups(cell);
      if (all.length < 2) return all.length ? this.copy(book, all[0]) : undefined;
      return { text: all.map(group => textOf(book, group)).filter(text => text !== undefined).join('\n') };
    },
    /** One output for an editor of its own. There is one such editor. */
    alone(book, group, budget) {
      renderers.clear(book, ALONE);
      const part = show(book, ALONE, group, budget);
      return Object.assign(part, clip(part.text, maxText));
    },
    /** All outputs of a cell, or one of them, as a file. */
    whole(book, cell, id) {
      const wanted = id === undefined ? groups(cell) : [find(cell, id)].filter(Boolean);
      const texts = wanted.map(group => textOf(book, group, true)).filter(text => text !== undefined);
      if (texts.length < 2) return texts[0];
      return texts.map((text, i) => `Cell output ${i + 1} of ${texts.length}\n${text}`).join('\n');
    },
    image(book, group) {
      const { mime } = shown(book, group);
      if (!mime.startsWith('image/')) return;
      return { name: 'image.' + (endings[mime] ?? 'png'), data: base64(group.items.find(item => item.mime === mime)) };
    },
    ways(book, group) {
      const ways = choices(book, group);
      return { ways, current: pickFirst(book, group, ways)[0] };
    },
    /** Outputs of this kind are shown the same way from now on. */
    prefer(book, group, way) {
      book.picks.set(group.id, way);
      order.prioritize(way.mime, choices(book, group).map(({ mime }) => mime));
      renderers.prefer(book, way);
    },
  };
}

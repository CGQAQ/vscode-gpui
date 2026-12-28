// Find in a page for browsers that don't tell how many matches there are. It
// counts them and marks them with the highlights of CSS, so the page itself
// stays as it is. Elements can hide the properties of a form by their names,
// so every property is read through its prototype.
(request => {
  'use strict';
  const MOST = 10000, ALL = 'code-gpui-match', NOW = 'code-gpui-match-now';
  const reader = type => key => {
    const { get, value } = Object.getOwnPropertyDescriptor(type.prototype, key);
    return get ? node => get.call(node) : (node, ...args) => value.call(node, ...args);
  };
  const [nodeType, nodeValue, firstChild, nextSibling, parentNode, isConnected, ownerDocument] =
    ['nodeType', 'nodeValue', 'firstChild', 'nextSibling', 'parentNode', 'isConnected', 'ownerDocument'].map(reader(Node));
  const [localName, hasAttribute, shadowRoot, assignedSlot, boxOf] =
    ['localName', 'hasAttribute', 'shadowRoot', 'assignedSlot', 'getBoundingClientRect'].map(reader(Element));
  const contentDocument = reader(HTMLIFrameElement)('contentDocument');
  const assignedNodes = reader(HTMLSlotElement)('assignedNodes');
  const viewOf = node => (nodeType(node) === Node.DOCUMENT_NODE ? node : ownerDocument(node)).defaultView;
  const isElement = node => nodeType(node) === Node.ELEMENT_NODE;

  // The match of the last time, and what has to go away at the end.
  const state = window[Symbol.for('code-gpui.find')] ??= { now: undefined, views: new Set(), sheets: new Map() };

  function clear() {
    for (const view of state.views) {
      for (const name of [ALL, NOW]) view.CSS?.highlights.delete(name);
    }
    state.views.clear();
  }

  function stop() {
    clear();
    for (const [root, sheet] of state.sheets) root.adoptedStyleSheets = [...root.adoptedStyleSheets].filter(one => one !== sheet);
    state.sheets.clear();
    const { now } = state;
    state.now = undefined;
    const selection = getSelection();
    if (!request.keep) selection.removeAllRanges();
    else if (now && isConnected(now.startContainer)) {
      const own = viewOf(now.startContainer).getSelection();
      own.removeAllRanges();
      own.addRange(now);
    }
  }

  // Before macOS 14.2 the page only goes from one match to the next.
  if (!window.CSS?.highlights || !window.Highlight) {
    const selection = getSelection();
    if (request.how === 'stop') return request.keep || selection.removeAllRanges(), '{}';
    if (request.how === 'text' && selection.rangeCount) selection.collapseToStart();
    const found = window.find(request.text, request.case, request.how === 'previous', true);
    return JSON.stringify({ at: 0, count: found ? 1 : 0 });
  }
  if (request.how === 'stop') return stop(), '{}';

  // Letters that people don't tell apart. Each stays one letter.
  const plain = text => text.replace(/[\t\f\u00a0]/g, ' ').replace(/[\u2018\u2019\u201b]/g, "'").replace(/[\u201c\u201d\u201f]/g, '"');
  const UNSEEN = new Set(['script', 'style', 'noscript', 'template', 'head', 'title', 'textarea', 'select', 'object', 'embed', 'audio', 'video', 'canvas']);
  const BREAKS = new Set(['br', 'hr', 'iframe', 'img', 'text']);

  /** Texts that a person reads without a break, and where their letters are. */
  function read(document) {
    const runs = [];
    let run = { text: '', parts: [] };
    const end = () => {
      if (run.text) runs.push(run);
      run = { text: '', parts: [] };
    };
    const add = (node, keeps) => {
      const value = nodeValue(node);
      let from = 0;
      const put = to => {
        if (to <= from) return;
        run.parts.push([run.text.length, node, from]);
        const text = plain(value.slice(from, to));
        run.text += keeps ? text : text.replace(/[\r\n]/g, ' ');
      };
      // Many blanks are drawn as one, and none at the start of a line. A soft
      // hyphen is only there where a line ends.
      for (const { 0: found, index: at } of value.matchAll(keeps ? /\u00ad+/g : /[\t\n\f\r ]+|\u00ad+/g)) {
        const shown = found[0] !== '\u00ad' && (at > from || !/^$| $/.test(run.text));
        if (shown && found.length === 1) continue;
        put(shown ? at + 1 : at);
        from = at + found.length;
      }
      put(value.length);
    };
    const visit = (node, style) => {
      if (nodeType(node) === Node.TEXT_NODE) {
        if (style.visibility === 'visible') add(node, /^(pre|break)/.test(style.whiteSpace));
        return;
      }
      if (!isElement(node)) return;
      const name = localName(node);
      if (UNSEEN.has(name)) return;
      const own = viewOf(node).getComputedStyle(node);
      if (own.display === 'none' || own.contentVisibility === 'hidden') return;
      const whole = !['inline', 'contents'].includes(own.display) || BREAKS.has(name);
      if (whole) end();
      const inner = name === 'iframe' && own.visibility === 'visible' && contentDocument(node);
      if (inner) runs.push(...read(inner));
      else if (name !== 'iframe') {
        const given = name === 'slot' ? assignedNodes(node, { flatten: true }) : [];
        for (const one of given) visit(one, own);
        if (!given.length) inside(shadowRoot(node) ?? node, own);
      }
      if (whole) end();
    };
    const inside = (parent, style) => {
      const folded = isElement(parent) && localName(parent) === 'details' && !hasAttribute(parent, 'open');
      for (let child = firstChild(parent); child; child = nextSibling(child)) {
        if (!folded || isElement(child) && localName(child) === 'summary') visit(child, style);
      }
    };
    const root = document.documentElement;
    if (root) visit(root);
    end();
    return runs;
  }

  function place({ parts }, at) {
    let low = 0, high = parts.length - 1;
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (parts[middle][0] <= at) low = middle;
      else high = middle - 1;
    }
    const [start, node, offset] = parts[low];
    return [node, offset + at - start];
  }

  function matches() {
    const text = plain(request.text).replace(/\s+/g, ' ');
    const pattern = new RegExp(text.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&'), request.case ? 'gu' : 'giu');
    const found = [];
    if (!text) return found;
    for (const run of read(document)) {
      for (const { 0: hit, index } of run.text.matchAll(pattern)) {
        const [node, offset] = place(run, index), [last, before] = place(run, index + hit.length - 1);
        const range = ownerDocument(node).createRange();
        range.setStart(node, offset);
        range.setEnd(last, before + 1);
        // It can be in two trees, or a page does not show it after all.
        if (range.startContainer !== node || !range.getClientRects().length) continue;
        found.push(range);
        if (found.length === MOST) return found;
      }
    }
    return found;
  }

  /** Where the search goes on. */
  function choose(found) {
    const { now } = state, { how } = request;
    const selection = getSelection();
    const from = now && isConnected(now.startContainer) ? now : selection.rangeCount ? selection.getRangeAt(0) : undefined;
    if (!from) return 0;
    const order = range => {
      try {
        return range.compareBoundaryPoints(Range.START_TO_START, from);
      } catch {
        return undefined;
      }
    };
    const orders = found.map(order), here = orders.indexOf(0);
    if (how === 'previous') return ((here < 0 ? orders.findLastIndex(one => one < 0) + 1 : here) - 1 + found.length) % found.length;
    if (how === 'next' && here >= 0) return (here + 1) % found.length;
    return Math.max(orders.findIndex(one => one >= 0), 0);
  }

  const COLORS = `::highlight(${ALL}) { background-color: #ffe066; color: #000; }
    ::highlight(${NOW}) { background-color: #ff9632; color: #000; }`;

  function mark(found, now) {
    clear();
    const views = new Map(), roots = new Set();
    for (const range of found) {
      const node = range.startContainer, view = viewOf(node);
      if (!views.has(view)) views.set(view, new view.Highlight());
      if (range !== now) views.get(view).add(range);
      let root = node;
      for (let next = root; next; next = parentNode(root)) root = next;
      roots.add(root);
    }
    for (const [view, all] of views) {
      view.CSS.highlights.set(ALL, all);
      state.views.add(view);
    }
    if (now) {
      const view = viewOf(now.startContainer), one = new view.Highlight(now);
      one.priority = 1;
      view.CSS.highlights.set(NOW, one);
    }
    // Rules of a document don't count inside of its shadow trees.
    for (const root of roots) {
      let sheet = state.sheets.get(root);
      if (!sheet) {
        sheet = new (viewOf(root).CSSStyleSheet)();
        sheet.replaceSync(COLORS);
        state.sheets.set(root, sheet);
      }
      const others = [...root.adoptedStyleSheets];
      if (!others.includes(sheet)) root.adoptedStyleSheets = [...others, sheet];
    }
  }

  /** Scrolls everything around the match, but only if it is out of sight. */
  function reveal(range) {
    const away = (from, to, low, high) => from >= low && to <= high ? 0 : (from + to - low - high) / 2;
    const scroll = (target, { left, top, width, height }) => {
      const box = measure();
      const by = { left: away(box.left, box.right, left, left + width), top: away(box.top, box.bottom, top, top + height) };
      if (by.left || by.top) target.scrollBy({ ...by, behavior: 'instant' });
    };
    let measure = () => range.getBoundingClientRect(), node = range.startContainer;
    for (;;) {
      const view = viewOf(node);
      for (let one = node; one; one = (isElement(one) ? assignedSlot(one) : undefined) ?? parentNode(one) ?? one.host) {
        if (!isElement(one) || one === view.document.scrollingElement) continue;
        const { overflowX, overflowY } = view.getComputedStyle(one);
        if (!/auto|scroll|hidden/.test(overflowX + overflowY)) continue;
        const { left, top } = boxOf(one);
        scroll(one, { left: left + one.clientLeft, top: top + one.clientTop, width: one.clientWidth, height: one.clientHeight });
      }
      scroll(view, { left: 0, top: 0, width: view.innerWidth, height: view.innerHeight });
      const frame = view === window ? undefined : view.frameElement;
      if (!frame) return;
      const inner = measure();
      measure = () => {
        const { left, top } = boxOf(frame), x = left + frame.clientLeft, y = top + frame.clientTop;
        return { left: x + inner.left, right: x + inner.right, top: y + inner.top, bottom: y + inner.bottom };
      };
      node = frame;
    }
  }

  const found = matches();
  const at = found.length ? choose(found) : -1, now = found[at];
  // Nothing is found while someone types: a shorter text goes on from here.
  if (now) state.now = now;
  mark(found, now);
  if (now) reveal(now);
  return JSON.stringify({ at: at + 1, count: found.length });
})

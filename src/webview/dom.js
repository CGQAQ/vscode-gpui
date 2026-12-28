// Read-only DOM queries for an approved browser session. This runs in an
// isolated world, so the page cannot see or replace anything defined here.
// Named images and form controls still shadow properties of the document and
// of forms, even in this world. Read every property through its prototype.
(request => {
  'use strict';
  const MAX_NODES = 10000, MAX_TEXT = 4 * 1024 * 1024;
  const refuse = reason => { throw { reason }; };
  const reader = type => key => {
    const { get, value } = Object.getOwnPropertyDescriptor(type.prototype, key);
    return get ? node => get.call(node) : (node, ...args) => value.call(node, ...args);
  };
  const [nodeType, nodeName, nodeValue, firstChild, nextSibling, parentNode, baseURI, isConnected, ownerDocument] =
    ['nodeType', 'nodeName', 'nodeValue', 'firstChild', 'nextSibling', 'parentNode', 'baseURI', 'isConnected', 'ownerDocument']
      .map(reader(Node));
  const [attributes, localName, namespaceURI, outerHTML, boxOf, rectsOf] =
    ['attributes', 'localName', 'namespaceURI', 'outerHTML', 'getBoundingClientRect', 'getClientRects'].map(reader(Element));
  const [documentURI, compatMode] = ['documentURI', 'compatMode'].map(reader(Document));

  // A new document starts with a new token, so an ID can never name a node
  // on another page. Symbols are safe from elements named after a global.
  const key = Symbol.for('code-gpui.dom');
  const state = window[key] ??= {
    token: Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(36)).join('-'),
    last: 0, ids: new WeakMap(), nodes: new Map(), watches: new Map(),
  };

  function idOf(node) {
    let id = state.ids.get(node);
    if (!id) {
      state.ids.set(node, id = ++state.last);
      state.nodes.set(id, new WeakRef(node));
    }
    return id;
  }

  function find(id) {
    const node = state.nodes.get(id)?.deref();
    if (!node) state.nodes.delete(id);
    if (!node || !isConnected(node) || (node !== document && ownerDocument(node) !== document)) refuse('node');
    return node;
  }

  let nodes = 0, size = 0;
  const text = value => {
    if ((size += value.length) > MAX_TEXT) refuse('large');
    return value;
  };
  const isElement = node => nodeType(node) === Node.ELEMENT_NODE;
  const isParent = node => [Node.ELEMENT_NODE, Node.DOCUMENT_NODE].includes(nodeType(node));

  // What one session was told about the page. It hears of changes to these
  // nodes only: their attributes and text, the number of their children, and
  // the children themselves once it has them.
  class Watch {
    known = new WeakSet();
    pairs = new WeakMap();
    counts = new WeakMap();
    children = new WeakMap();
    parents = new Set();
    elements = new Set();
    texts = new Set();

    constructor({ whitespace, turn }) {
      Object.assign(this, { whitespace, turn });
      this.observer = new MutationObserver(records => this.note(records));
      this.observer.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    }

    /** Only which nodes changed. What they are like is read when it is sent. */
    note(records) {
      for (const { type, target } of records) {
        if (type === 'childList') this.parents.add(target);
        else if (type === 'attributes') this.elements.add(target);
        else {
          this.texts.add(target);
          // Text that is blank is left out, so it can come and go.
          const parent = parentNode(target);
          if (parent) this.parents.add(parent);
        }
      }
      if (this.ready) this.timer ??= setTimeout(() => this.ready?.(), 50);
    }

    get changed() {
      return this.parents.size + this.elements.size + this.texts.size > 0;
    }

    learn(node, list) {
      this.known.add(node);
      if (isElement(node)) this.pairs.set(node, new Map(pairsOf(node)));
      if (list) this.children.set(node, list);
      if (isParent(node)) this.counts.set(node, list?.length ?? [...children(node)].length);
    }

    forget(node) {
      const list = this.children.get(node) ?? [];
      this.known.delete(node);
      this.children.delete(node);
      list.forEach(child => this.forget(child));
    }

    /** The events for everything that changed since the last time. */
    take() {
      // The limits are for one answer, and this script gives many.
      nodes = size = 0;
      const events = [], moved = [];
      const add = (method, params) => events.push({ method: 'DOM.' + method, params });
      const { parents, elements, texts } = this;
      Object.assign(this, { parents: new Set(), elements: new Set(), texts: new Set() });
      // A node that moved has to leave its old place first.
      for (const parent of parents) {
        if (!this.known.has(parent) || !isConnected(parent)) continue;
        const now = [...children(parent)], old = this.children.get(parent);
        if (!old) {
          if (this.counts.get(parent) !== now.length) add('childNodeCountUpdated', { nodeId: idOf(parent), childNodeCount: now.length });
          this.counts.set(parent, now.length);
          continue;
        }
        const stays = new Set(now);
        const shown = old.filter(child => stays.has(child));
        for (const child of old) if (!stays.has(child)) this.leave(parent, child, add);
        moved.push([parent, now, shown]);
      }
      for (const element of elements) {
        const old = this.known.has(element) && isConnected(element) && this.pairs.get(element);
        if (!old) continue;
        const now = new Map(pairsOf(element)), nodeId = idOf(element);
        for (const [name, value] of now) if (old.get(name) !== value) add('attributeModified', { nodeId, name: text(name), value: text(value) });
        for (const name of old.keys()) if (!now.has(name)) add('attributeRemoved', { nodeId, name: text(name) });
        this.pairs.set(element, now);
      }
      for (const node of texts) {
        if (this.known.has(node) && isConnected(node)) add('characterDataModified', { nodeId: idOf(node), characterData: text(nodeValue(node)) });
      }
      for (const [parent, now, shown] of moved) {
        const parentNodeId = idOf(parent);
        for (const [at, child] of now.entries()) {
          if (shown[at] === child) continue;
          const before = shown.indexOf(child, at);
          if (before >= 0) {
            this.leave(parent, child, add);
            shown.splice(before, 1);
          }
          shown.splice(at, 0, child);
          const previousNodeId = at ? idOf(now[at - 1]) : 0;
          add('childNodeInserted', { parentNodeId, previousNodeId, node: describe(child, 0) });
        }
        this.children.set(parent, now);
        this.counts.set(parent, now.length);
      }
      if (events.length > MAX_NODES) refuse('large');
      return events;
    }

    leave(parent, child, add) {
      this.forget(child);
      add('childNodeRemoved', { parentNodeId: idOf(parent), nodeId: idOf(child) });
    }

    /** Ends with the next change or after a while. Tells whether nobody else waits since then. */
    wait(patience) {
      this.ready?.(false);
      return new Promise(resolve => {
        const end = setTimeout(() => this.ready?.(), patience);
        this.ready = (last = true) => {
          clearTimeout(end);
          clearTimeout(this.timer);
          this.ready = this.timer = undefined;
          resolve(last);
        };
        if (this.changed) this.timer = setTimeout(() => this.ready?.(), 0);
      });
    }

    end() {
      this.observer.disconnect();
      this.ready?.();
    }
  }

  function unwatch(session) {
    state.watches.get(session)?.end();
    state.watches.delete(session);
  }
  const watch = () => state.watches.get(request.session);
  // A session that asked for the document again has a new watch. A request
  // that was still on its way must not take the changes noted there.
  const followed = () => {
    const one = watch();
    return one?.turn === request.turn ? one : undefined;
  };

  function* children(node) {
    const whitespace = request.whitespace ?? watch()?.whitespace;
    for (let child = firstChild(node); child; child = nextSibling(child)) {
      const blank = nodeType(child) === Node.TEXT_NODE && !/[^\t\n\f\r ]/.test(nodeValue(child));
      if (whitespace || !blank) yield child;
    }
  }

  const pairsOf = node => Array.from(attributes(node), ({ name, value }) => [name, value]);
  const pairs = node => pairsOf(node).flat().map(text);

  function describe(node, depth, parentId) {
    if (++nodes > MAX_NODES) refuse('large');
    const type = nodeType(node), id = idOf(node);
    const result = {
      nodeId: id, parentId, backendNodeId: id, nodeType: type, nodeName: text(nodeName(node)),
      localName: isElement(node) ? localName(node) : '', nodeValue: text(nodeValue(node) ?? ''),
    };
    if (isElement(node)) {
      result.attributes = pairs(node);
      if (namespaceURI(node) === 'http://www.w3.org/2000/svg') result.isSVG = true;
    }
    if (type === Node.DOCUMENT_NODE) {
      Object.assign(result, {
        documentURL: documentURI(node), baseURL: baseURI(node), xmlVersion: '',
        compatibilityMode: compatMode(node) === 'BackCompat' ? 'QuirksMode' : 'NoQuirksMode',
      });
    }
    if (type === Node.DOCUMENT_TYPE_NODE) Object.assign(result, { publicId: node.publicId, systemId: node.systemId });
    if (!isParent(node)) {
      watch()?.learn(node);
      return result;
    }
    const list = [...children(node)];
    result.childNodeCount = list.length;
    // Like Chromium, include a lone text child without counting it as a level.
    const lone = request.op !== 'describe' && list.length === 1 && nodeType(list[0]) === Node.TEXT_NODE;
    const whole = depth > 0 || lone;
    watch()?.learn(node, whole ? list : undefined);
    if (whole) result.children = list.map(child => describe(child, depth - 1, id));
    return result;
  }

  // The HTML serializer covers elements. XMLSerializer writes comments, text
  // and doctypes the same way, except for text inside a script or style.
  function html(node) {
    if (isElement(node)) return text(outerHTML(node));
    if (node === document) {
      let result = '';
      for (let child = firstChild(node); child; child = nextSibling(child)) result += html(child);
      return result;
    }
    const parent = nodeType(node) === Node.TEXT_NODE && parentNode(node);
    if (parent && isElement(parent) && ['script', 'style'].includes(localName(parent))) return text(nodeValue(node));
    return text(new XMLSerializer().serializeToString(node));
  }

  /** Corners from the top left one on, as Chromium tells them. */
  const corners = ({ left, top, right, bottom }) => [left, top, right, top, right, bottom, left, bottom];

  /** The boxes of an element, or only the areas of a node. */
  function measure(node) {
    const range = document.createRange();
    range.selectNode(node);
    const areas = [...(isElement(node) ? rectsOf(node) : range.getClientRects())];
    if (request.quads) return areas.length ? { quads: areas.map(corners) } : refuse('quads');
    if (!isElement(node) || !areas.length) refuse('box');
    const { left, top, right, bottom } = boxOf(node), style = getComputedStyle(node);
    const side = (kind, name, end = '') => parseFloat(style.getPropertyValue(kind + '-' + name + end)) || 0;
    const within = (box, sign, kind, end) => ({
      left: box.left + sign * side(kind, 'left', end), top: box.top + sign * side(kind, 'top', end),
      right: box.right - sign * side(kind, 'right', end), bottom: box.bottom - sign * side(kind, 'bottom', end),
    });
    const border = { left, top, right, bottom };
    const padding = within(border, 1, 'border', '-width'), content = within(padding, 1, 'padding');
    const model = { content, padding, border, margin: within(border, -1, 'margin') };
    for (const name of Object.keys(model)) model[name] = corners(model[name]);
    return { model: { ...model, width: Math.round(right - left), height: Math.round(bottom - top) } };
  }

  const levels = () => request.depth === -1 ? Infinity : request.depth;

  function run() {
    if (location.origin !== request.origin) refuse('origin');
    if (request.op === 'document') {
      unwatch(request.session);
      if (request.session) state.watches.set(request.session, new Watch(request));
      return { token: state.token, root: describe(document, levels()) };
    }
    if (request.document !== state.token) refuse('stale');
    if (request.op === 'unwatch') return followed() && unwatch(request.session);
    const node = find(request.node);
    switch (request.op) {
      case 'describe': return describe(node, levels());
      case 'children': {
        if (!isParent(node)) return null;
        const list = [...children(node)];
        watch()?.learn(node, list);
        return list.map(child => describe(child, levels() - 1, request.node));
      }
      case 'attributes':
        if (!isElement(node)) refuse('kind');
        return pairs(node);
      case 'html': return html(node);
      case 'select': {
        if (!isParent(node)) refuse('kind');
        const query = reader(node === document ? Document : Element)('querySelectorAll');
        let found;
        try { found = query(node, request.selector); } catch { refuse('selector'); }
        found = Array.from(request.all ? found : [...found].slice(0, 1));
        if (found.length > MAX_NODES) refuse('large');
        // What the session knows of a node already stays as it is.
        for (const one of found) if (!watch()?.known.has(one)) watch()?.learn(one);
        return found.map(idOf);
      }
      // WebView2 measures the node itself.
      case 'measure': return request.own ? measure(node) : node;
      default: return refuse('kind');
    }
  }

  const answer = work => {
    try {
      const value = work();
      return value instanceof Node ? value : JSON.stringify({ value: value ?? null });
    } catch (error) {
      // Deeply nested documents can exhaust the stack before the node limit.
      return JSON.stringify({ error: error.reason ?? (error instanceof RangeError ? 'large' : 'failed') });
    }
  };
  if (request.op !== 'changes') return answer(run);
  const changes = () => {
    if (location.origin !== request.origin) refuse('origin');
    if (request.document !== state.token || !followed()) refuse('stale');
    try {
      return followed().take();
    } catch (error) {
      // Someone who can't follow has to look at all of it again.
      unwatch(request.session);
      throw error;
    }
  };
  // Without patience, whoever asks waits instead.
  const waits = request.patience && request.document === state.token && followed();
  return waits ? waits.wait(request.patience).then(last => answer(last ? changes : () => [])) : answer(changes);
})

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
  const [attributes, localName, namespaceURI, outerHTML] =
    ['attributes', 'localName', 'namespaceURI', 'outerHTML'].map(reader(Element));
  const [documentURI, compatMode] = ['documentURI', 'compatMode'].map(reader(Document));

  // A new document starts with a new token, so an ID can never name a node
  // on another page. Symbols are safe from elements named after a global.
  const key = Symbol.for('code-gpui.dom');
  const state = window[key] ??= {
    token: Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(36)).join('-'),
    last: 0, ids: new WeakMap(), nodes: new Map(),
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

  function* children(node) {
    for (let child = firstChild(node); child; child = nextSibling(child)) {
      const blank = nodeType(child) === Node.TEXT_NODE && !/[^\t\n\f\r ]/.test(nodeValue(child));
      if (request.whitespace || !blank) yield child;
    }
  }

  const pairs = node => Array.from(attributes(node), ({ name, value }) => [text(name), text(value)]).flat();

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
    if (!isParent(node)) return result;
    const list = [...children(node)];
    result.childNodeCount = list.length;
    // Like Chromium, include a lone text child without counting it as a level.
    const lone = request.op !== 'describe' && list.length === 1 && nodeType(list[0]) === Node.TEXT_NODE;
    if (depth > 0 || lone) result.children = list.map(child => describe(child, depth - 1, id));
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

  const levels = () => request.depth === -1 ? Infinity : request.depth;

  function run() {
    if (location.origin !== request.origin) refuse('origin');
    if (request.op === 'document') return { token: state.token, root: describe(document, levels()) };
    if (request.document !== state.token) refuse('stale');
    const node = find(request.node);
    switch (request.op) {
      case 'describe': return describe(node, levels());
      case 'children':
        if (!isParent(node)) return null;
        return [...children(node)].map(child => describe(child, levels() - 1, request.node));
      case 'attributes':
        if (!isElement(node)) refuse('kind');
        return pairs(node);
      case 'html': return html(node);
      case 'select': {
        if (!isParent(node)) refuse('kind');
        const query = reader(node === document ? Document : Element)('querySelectorAll');
        let found;
        try { found = query(node, request.selector); } catch { refuse('selector'); }
        if (!request.all) return found.length ? [idOf(found[0])] : [];
        if (found.length > MAX_NODES) refuse('large');
        return Array.from(found, idOf);
      }
      default: return refuse('kind');
    }
  }

  try {
    return JSON.stringify({ value: run() });
  } catch (error) {
    // Deeply nested documents can exhaust the stack before the node limit.
    return JSON.stringify({ error: error.reason ?? (error instanceof RangeError ? 'large' : 'failed') });
  }
})

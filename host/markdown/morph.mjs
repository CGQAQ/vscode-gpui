// Turns one tree of the page into another and keeps every element that is in
// both, so that images, open details and the scroll position stay as they are.
const same = (a, b) => a.nodeType === b.nodeType && a.nodeName === b.nodeName && a.namespaceURI === b.namespaceURI;

function attributes(from, to) {
  for (const { namespaceURI, name, value } of to.attributes) {
    if (from.getAttribute(name) !== value) from.setAttributeNS(namespaceURI, name, value);
  }
  for (const { name } of [...from.attributes]) if (!to.hasAttribute(name)) from.removeAttribute(name);
}

export default function morph(root, target, { childrenOnly, onBeforeElUpdated = () => true, addChild }) {
  function update(from, to) {
    if (from.nodeType !== Node.ELEMENT_NODE) {
      if (from.nodeValue !== to.nodeValue) from.nodeValue = to.nodeValue;
    } else if (onBeforeElUpdated(from, to)) {
      attributes(from, to);
      children(from, to);
    }
  }

  // An element with an id only becomes one with the same id. One without an
  // id becomes the next of its kind, unless that is needed further down.
  function children(from, to) {
    const next = [...to.childNodes];
    const wanted = new Set(next.map(node => node.id).filter(Boolean));
    const named = new Map([...from.children].filter(node => wanted.has(node.id)).map(node => [node.id, node]));
    let cursor = from.firstChild;
    for (const node of next) {
      let match = node.id ? named.get(node.id) : undefined;
      if (match && !same(match, node)) match = undefined;
      if (!match) {
        for (let old = cursor; old; old = old.nextSibling) {
          if (same(old, node) && !(node.id ? named.has(old.id) : wanted.has(old.id))) { match = old; break; }
          if (wanted.has(old.id)) break;
        }
      }
      if (!match) {
        // Children are added at the end first, where their scripts can run.
        const place = cursor;
        addChild(from, node);
        if (place) from.insertBefore(node, place);
        continue;
      }
      named.delete(node.id);
      while (cursor && cursor !== match && !named.has(cursor.id)) {
        const old = cursor;
        cursor = cursor.nextSibling;
        old.remove();
      }
      if (cursor === match) cursor = cursor.nextSibling;
      else from.insertBefore(match, cursor);
      update(match, node);
    }
    while (cursor) {
      const old = cursor;
      cursor = cursor.nextSibling;
      old.remove();
    }
  }

  if (childrenOnly) children(root, target);
  else update(root, target);
  return root;
}

import { CDPErrorCode } from 'vs/platform/browserView/common/cdp/types.js';

// Each method becomes one typed query. The native side runs a fixed script
// for it, so neither CDP parameters nor expressions reach the page as code.
const METHODS = {
  'DOM.enable': ['includeWhitespace'],
  'DOM.disable': [],
  'DOM.getDocument': ['depth', 'pierce'],
  'DOM.requestChildNodes': ['nodeId', 'depth', 'pierce'],
  'DOM.describeNode': ['nodeId', 'backendNodeId', 'depth', 'pierce'],
  'DOM.getAttributes': ['nodeId'],
  'DOM.getOuterHTML': ['nodeId', 'backendNodeId'],
  'DOM.querySelector': ['nodeId', 'selector'],
  'DOM.querySelectorAll': ['nodeId', 'selector'],
  'DOM.getBoxModel': ['nodeId', 'backendNodeId'],
  'DOM.getContentQuads': ['nodeId', 'backendNodeId'],
};

const REASONS = {
  origin: 'The tab moved to a site this session cannot read. Start a new session.',
  stale: 'Document needs to be requested first',
  node: 'Could not find node with given id',
  kind: 'Node is not an Element',
  selector: 'DOM Error while querying',
  large: 'The page content is too large. Request a smaller depth or a more specific node.',
  box: 'Could not compute box model.', quads: 'Could not compute content quads.',
};

const integer = (value, min) => Number.isInteger(value) && value >= min && value < 2 ** 31;

export function isDomMethod(method) {
  return Object.hasOwn(METHODS, method);
}

const ask = (session, query, request) => request({
  type: 'browserTab', op: 'inspect', id: session.tab.dto.id, origin: session.origin, query,
}, session.source.token);

/** The page stops noting changes for this session. */
export function forgetDom(session, request) {
  const { document, turn } = session.dom;
  session.dom.turn = undefined;
  // The answer to this comes after the session ends, so nobody waits for it.
  if (document) void request({
    type: 'browserTab', op: 'inspect', id: session.tab.dto.id, origin: session.origin,
    query: { op: 'unwatch', document, session: session.number, turn },
  }).catch(() => {});
}

// Sends changes as long as the session has this document. The page answers
// when something changed, and with nothing after a while.
async function follow(session, turn, request, send) {
  const { dom } = session, { document } = dom;
  const goes = () => dom.turn === turn && session.dom === dom && !session.source.token.isCancellationRequested;
  while (goes()) {
    const reply = await ask(session, { op: 'changes', document, session: session.number, turn }, request);
    if (!goes()) return;
    if (!reply.ok || !reply.value) {
      // The page is busy, or another one comes.
      await new Promise(resolve => setTimeout(resolve, 1000).unref());
      continue;
    }
    const { value, error } = reply.value;
    if (error === 'large') {
      // Too much changed to tell. The client asks for all of it again.
      dom.turn = dom.document = undefined;
      return send({ method: 'DOM.documentUpdated', params: {} });
    }
    if (error || !Array.isArray(value)) return;
    for (const event of value) if (goes()) await send(event);
  }
}

export async function handleDom(session, method, params, { request, failure, invalid }) {
  const { nodeId, backendNodeId, depth, selector, includeWhitespace = 'none' } = params;
  if (Object.keys(params).some(key => !METHODS[method].includes(key))) return invalid();
  // Frames and shadow roots are never included in a reply.
  if (params.pierce !== undefined && params.pierce !== false) return invalid();
  if (depth !== undefined && !integer(depth, -1)) return invalid();
  const unavailable = reason => failure(CDPErrorCode.ServerError,
    Object.hasOwn(REASONS, reason) ? REASONS[reason] : 'The page could not be inspected.');

  if (method === 'DOM.enable') {
    if (!['none', 'all'].includes(includeWhitespace)) return invalid();
    Object.assign(session.dom, { events: true, whitespace: includeWhitespace === 'all' });
    return { result: {} };
  }
  if (method === 'DOM.disable') {
    if (!session.dom.events) return failure(CDPErrorCode.ServerError, "DOM agent hasn't been enabled");
    forgetDom(session, request);
    session.dom = { events: false, whitespace: false };
    return { result: {} };
  }

  const { whitespace } = session.dom, own = session.number;
  const query = async fields => {
    const reply = await ask(session, fields, request);
    return reply.ok && reply.value ? reply.value : { error: 'failed' };
  };

  if (method === 'DOM.getDocument') {
    // The page tells the requests of one session apart by this number.
    const turn = ++session.turns;
    const { value, error } = await query({ op: 'document', depth: depth ?? 2, whitespace, session: own, turn });
    if (error) return unavailable(error);
    // Chromium also starts sending document updates after this request.
    Object.assign(session.dom, { events: true, document: value.token, turn });
    return { result: { root: value.root }, after: send => follow(session, turn, request, send) };
  }

  const either = METHODS[method].includes('backendNodeId');
  const ids = [nodeId, backendNodeId].filter(id => id !== undefined);
  if (either && !ids.length) return failure(CDPErrorCode.ServerError, 'Either nodeId, backendNodeId or objectId must be specified');
  if (ids.length !== 1 || !integer(ids[0], 0)) return invalid();
  if (METHODS[method].includes('selector') && (typeof selector !== 'string' || !selector.isWellFormed() || selector.length > 4096)) return invalid();
  const { document } = session.dom;
  if (!document) return unavailable('stale');
  const [node] = ids;
  const send = async (fields, result) => {
    const { value, error } = await query({ document, node, ...fields });
    return error ? unavailable(error) : result(value);
  };
  switch (method) {
    case 'DOM.requestChildNodes':
      return send({ op: 'children', depth: depth ?? 1, whitespace, session: own }, nodes => ({
        events: nodes ? [{ method: 'DOM.setChildNodes', params: { parentId: node, nodes } }] : [], result: {},
      }));
    case 'DOM.describeNode':
      return send({ op: 'describe', depth: depth ?? 0, whitespace, session: own }, value => ({ result: { node: value } }));
    case 'DOM.getAttributes':
      return send({ op: 'attributes' }, attributes => ({ result: { attributes } }));
    case 'DOM.getOuterHTML':
      return send({ op: 'html' }, outerHTML => ({ result: { outerHTML } }));
    case 'DOM.getBoxModel':
    case 'DOM.getContentQuads':
      return send({ op: 'measure', quads: method === 'DOM.getContentQuads' }, result => ({ result }));
    case 'DOM.querySelector':
      return send({ op: 'select', selector, all: false, session: own }, ([id = 0]) => ({ result: { nodeId: id } }));
    default:
      return send({ op: 'select', selector, all: true, session: own }, nodeIds => ({ result: { nodeIds } }));
  }
}
